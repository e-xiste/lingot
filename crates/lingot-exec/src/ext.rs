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
//! **Fichiers (11 décembre 2026).** Un argument `file` est le contenu du
//! fichier reçu, lu dans le magasin d'objets (disque local ou seau) juste
//! avant l'appel ; au-delà de `[extensions] file_bytes`, `too_costly` sans
//! rien lire. Un résultat `file` est une entrée non fiable : une première
//! ligne (le nom, nettoyé comme celui d'un envoi), puis le contenu, dont le
//! type est reconnu à ses premiers octets, jamais au nom. Vide, sans ligne
//! de nom ou au-delà de la borne : l'appel échoue.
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
use lingot_ext::{Arg, Ret, Stop};
use lingot_store::db::ScanFn;
use lingot_store::objects::ObjectStore;
use lingot_store::value::{ColType, Value};
use lingot_store::{Schema, StoreError};
use std::ops::Bound;

/// Carburant d'une action pour ses appels `early`, et autant pour ses appels
/// faits dans la transaction, par défaut : la borne d'un appel
/// (`Limits::default`). L'application le règle par `[extensions] fuel` et
/// `transaction_fuel` ; chaque fonction porte les valeurs retenues.
pub const ACTION_FUEL: u64 = 100_000_000;

/// Pourquoi un appel n'a pas rendu de valeur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Carburant, mémoire ou résultat au-delà de la borne : laquelle.
    TooCostly(Over),
    /// Piège, ou résultat qui n'a pas le type déclaré : la cause, pour
    /// l'opérateur.
    Failed(String),
}

/// La borne qu'un appel a passée (rapport n° 63, m5). Avant, `too_costly`
/// ne disait ni laquelle ni quelle clé relever : six clés à essayer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// Le carburant de l'action.
    Fuel,
    /// La mémoire d'un appel (ou sa pile).
    Memory,
    /// Le résultat, de cette taille.
    Result(usize),
    /// Un fichier passé en argument, de cette taille.
    FileArgument(u64),
}

impl Over {
    /// La phrase pour l'opérateur et l'agent : la borne, sa valeur, la clé
    /// de `lingot.toml` à relever et son plafond. `in_tx` : l'appel s'est
    /// fait dans la transaction.
    pub fn why(&self, func: &ExtFn, in_tx: bool) -> String {
        use lingot_ext::caps;
        match self {
            Over::Fuel if in_tx => format!(
                "the calls made in the transaction spent `[extensions] transaction_fuel` ({} units): raise `transaction_fuel` in lingot.toml (at most {}; it is time the write thread is held), or give the call only the input of the action, so that it runs before the transaction under `fuel`",
                func.tx_fuel,
                caps::TRANSACTION_FUEL.1
            ),
            Over::Fuel => format!(
                "the calls of the action spent `[extensions] fuel` ({} units): raise `fuel` in lingot.toml (at most {}), or give the function less to do",
                func.limits.fuel,
                caps::FUEL.1
            ),
            Over::Memory => format!(
                "the call needed more than `[extensions] memory_bytes` ({} bytes) of memory or stack: raise `memory_bytes` in lingot.toml (at most {})",
                func.limits.memory_bytes,
                caps::MEMORY_BYTES.1
            ),
            Over::Result(len) => {
                let (key, now, cap) = match func.ret {
                    ColType::Json => ("json_bytes", func.json_bytes, caps::JSON_BYTES.1),
                    ColType::File => ("file_bytes", func.file_bytes, caps::FILE_BYTES.1),
                    _ => ("text_bytes", func.limits.result_bytes, caps::TEXT_BYTES.1),
                };
                format!(
                    "the result weighs {len} bytes, over `[extensions] {key}` ({now} bytes): raise `{key}` in lingot.toml (at most {cap}), or return less"
                )
            }
            Over::FileArgument(size) => format!(
                "the file passed to the function weighs {size} bytes, over `[extensions] file_bytes` ({} bytes): raise `file_bytes` in lingot.toml (at most {})",
                func.file_bytes,
                caps::FILE_BYTES.1
            ),
        }
    }
}

impl Failure {
    /// Le code que rend l'action. La cause va à l'opérateur, sur la sortie
    /// d'erreur : celle d'un piège, et la borne passée avec la clé à
    /// relever ; l'appelant ne reçoit que le code. `in_tx` : l'appel s'est
    /// fait dans la transaction.
    pub fn into_error(self, action: &str, func: &ExtFn, in_tx: bool) -> ExecError {
        match self {
            Failure::TooCostly(bound) => {
                eprintln!(
                    "lingot: action {action}: extension function {} (ext/{}): too_costly: {}",
                    func.name,
                    func.module_name,
                    bound.why(func, in_tx)
                );
                ExecError::Failed("too_costly".into())
            }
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
pub struct Prepared {
    calls: Vec<Early>,
    /// Le budget de l'action (`[extensions] fuel`).
    budget: u64,
}

/// Mêmes arguments. Un fichier se compare par son nom, sa taille et son
/// type : entre la préparation et la transaction, le fichier produit par un
/// appel passe de la mémoire au magasin d'objets, et reste le même fichier.
fn same_args(a: &[Value], b: &[Value]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (Value::File(f), Value::File(g)) => {
                f.name == g.name
                    && f.size == g.size
                    && f.kind == g.kind
                    && match (&f.object, &g.object) {
                        (Some(s), Some(t)) => s == t,
                        _ => true,
                    }
            }
            _ => x == y,
        })
}

impl Prepared {
    /// L'issue préparée pour l'instruction `stmt`, si elle a été calculée
    /// pour ces arguments-là.
    pub(crate) fn get(&self, stmt: usize, args: &[Value]) -> Option<Result<(Value, u64), Failure>> {
        self.calls
            .iter()
            .find(|e| e.stmt == stmt && same_args(&e.args, args))
            .map(|e| e.out.clone())
    }

    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }

    /// Carburant dépensé par ces appels : le compte de chacun, et le budget
    /// entier dès que l'un a échoué (rapport n° 61, M1 : le débit des appels
    /// d'un appelant se compte en carburant).
    pub fn spent(&self) -> u64 {
        if self.calls.iter().any(|e| e.out.is_err()) {
            return self.budget;
        }
        self.calls
            .iter()
            .map(|e| e.out.as_ref().map_or(0, |(_, used)| *used))
            .sum()
    }

    /// Les fichiers produits par ces appels, encore en mémoire : le serveur
    /// les range dans le magasin d'objets avant la transaction, hors du fil
    /// d'écriture, et note leur empreinte ici (`FileValue::object`).
    pub fn files_mut(&mut self) -> impl Iterator<Item = &mut lingot_store::value::FileValue> {
        self.calls.iter_mut().filter_map(|e| match &mut e.out {
            Ok((Value::File(f), _)) if f.content.is_some() => Some(&mut **f),
            _ => None,
        })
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
/// paramètres. À appeler hors du fil d'écriture ; coûte au plus le budget de
/// l'action (`[extensions] fuel`). `user` et `operator` : ceux que recevra
/// l'exécution. `objects` : le magasin où lire un argument `file`.
///
/// S'arrête au premier appel qui échoue, et à la première condition `check`
/// connue d'avance qui refuse : l'action s'arrêtera là, ou avant. Sans
/// compte, une action qui en demande un ne prépare rien.
pub fn prepare(schema: &Schema, action: &Action, params: &[Value], user: Option<u64>, operator: bool) -> Prepared {
    prepare_with(schema, action, params, user, operator, None)
}

/// Comme `prepare`, avec le magasin où lire un argument `file` reçu en
/// flux (le serveur l'y a rangé avant l'action).
pub fn prepare_with(
    schema: &Schema,
    action: &Action,
    params: &[Value],
    user: Option<u64>,
    operator: bool,
    objects: Option<&dyn ObjectStore>,
) -> Prepared {
    let budget = early_fuel(action);
    let mut done = Vec::new();
    let refused = match action.policy {
        Policy::Public => false,
        Policy::Expr(_) if action.policy.admits_anonymous() => operator,
        Policy::Authenticated | Policy::Expr(_) => user.is_none() || operator,
        Policy::Operator => !operator,
    };
    if refused || !has_early(action) {
        return Prepared { calls: done, budget };
    }
    let user = if operator { None } else { user };
    let nparams = action.params.len();
    let mut vals = params.to_vec();
    vals.resize(nparams + action.nlets, Value::Null);
    let mut known = Vec::new();
    let mut fuel = budget;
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
                        Err(_) => return Prepared { calls: done, budget },
                    }
                }
                let out = call_with(func, &argv, fuel, objects);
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
    Prepared { calls: done, budget }
}

/// Le budget de carburant des appels `early` d'une action : celui que
/// portent ses fonctions (`[extensions] fuel`).
pub fn early_fuel(action: &Action) -> u64 {
    action
        .stmts
        .iter()
        .find_map(|s| match s {
            CStmt::LetExtern { func, .. } => Some(func.limits.fuel),
            _ => None,
        })
        .unwrap_or(ACTION_FUEL)
}

/// Le budget de carburant des appels d'une action faits dans la
/// transaction (`[extensions] transaction_fuel`).
pub fn tx_fuel(action: &Action) -> u64 {
    action
        .stmts
        .iter()
        .find_map(|s| match s {
            CStmt::LetExtern { func, .. } => Some(func.tx_fuel),
            _ => None,
        })
        .unwrap_or(ACTION_FUEL)
}

/// Appelle `func` avec `args`, déjà évalués et du type déclaré, sous `fuel`
/// unités de carburant au plus. Rend aussi le carburant consommé.
pub fn call(func: &ExtFn, args: &[Value], fuel: u64) -> Result<(Value, u64), Failure> {
    call_with(func, args, fuel, None)
}

/// Comme `call`, avec le magasin où lire un argument `file` qui n'est pas
/// en mémoire.
pub fn call_with(
    func: &ExtFn,
    args: &[Value],
    fuel: u64,
    objects: Option<&dyn ObjectStore>,
) -> Result<(Value, u64), Failure> {
    if args.iter().any(|v| matches!(v, Value::Null)) {
        return Ok((Value::Null, 0));
    }
    // Le contenu des arguments `file`, lu avant l'appel.
    let mut contents: Vec<std::sync::Arc<[u8]>> = Vec::new();
    for v in args {
        if let Value::File(f) = v {
            contents.push(file_content(func, f, objects)?);
        }
    }
    let mut contents_it = contents.iter();
    let mut wire = Vec::with_capacity(args.len());
    for v in args {
        wire.push(match v {
            Value::Int(n) => Arg::Int(*n),
            Value::Bool(b) => Arg::Bool(*b),
            Value::Text(t) => Arg::Bytes(t.as_bytes()),
            Value::File(_) => match contents_it.next() {
                Some(c) => Arg::Bytes(c),
                None => return Err(failed("a file argument has no content")),
            },
            _ => return Err(failed("an argument has a type that does not cross the boundary")),
        });
    }
    call_wire(func, &wire, fuel)
}

/// L'appel d'une route `download ... through` : le document JSON de la
/// vue, passé au module tel quel. Rapport n° 63, M2 : sans passer par une
/// valeur, qui en ferait une copie de plus (256 Mio au plafond).
pub fn call_json(func: &ExtFn, doc: &str, fuel: u64) -> Result<(Value, u64), Failure> {
    call_wire(func, &[Arg::Bytes(doc.as_bytes())], fuel)
}

fn call_wire(func: &ExtFn, wire: &[Arg<'_>], fuel: u64) -> Result<(Value, u64), Failure> {
    let limits = lingot_ext::Limits {
        fuel: fuel.min(func.limits.fuel),
        ..func.limits
    };
    let (ret, used) = match func.module.call_bounded(&func.name, &func.sig, wire, &limits) {
        Ok(done) => done,
        Err(Stop::Fuel) => return Err(Failure::TooCostly(Over::Fuel)),
        Err(Stop::Memory) => return Err(Failure::TooCostly(Over::Memory)),
        // Un `file` porte sa ligne de nom ; un `json` se compte compact.
        Err(Stop::Result(len)) => return Err(Failure::TooCostly(Over::Result(len))),
        Err(Stop::Trap(why)) => return Err(failed(&why)),
    };
    let value = convert(func, ret)?;
    Ok((value, used))
}

/// Le contenu d'un argument `file` : en mémoire s'il vient d'un appel
/// précédent, sinon lu dans le magasin d'objets, où le serveur a rangé le
/// fichier reçu avant l'action. Jamais plus que `[extensions] file_bytes`.
fn file_content(
    func: &ExtFn,
    f: &lingot_store::value::FileValue,
    objects: Option<&dyn ObjectStore>,
) -> Result<std::sync::Arc<[u8]>, Failure> {
    if f.size > func.file_bytes as u64 {
        return Err(Failure::TooCostly(Over::FileArgument(f.size)));
    }
    if let Some(c) = &f.content {
        return Ok(c.clone());
    }
    let (Some(sha), Some(objects)) = (&f.object, objects) else {
        return Err(failed(
            "a file argument is not a received file: a stored file is not read back",
        ));
    };
    let mut out = Vec::with_capacity(f.size as usize);
    let read = objects
        .read(sha, 0, f.size)
        .and_then(|r| std::io::Read::read_to_end(&mut std::io::Read::take(r, f.size), &mut out));
    match read {
        Ok(_) if out.len() as u64 == f.size => Ok(out.into()),
        Ok(_) => Err(failed("a file argument is shorter in the object store than announced")),
        Err(e) => Err(failed(&format!(
            "cannot read a file argument from the object store: {e}"
        ))),
    }
}

/// Un résultat `file` : la première ligne est le nom, le reste le contenu.
/// Rien n'est cru : le nom est nettoyé comme celui d'un envoi (dernier
/// segment, sans caractère de contrôle, 1 024 caractères), le type vient des
/// premiers octets du contenu, la taille est bornée.
fn file_result(func: &ExtFn, bytes: Vec<u8>) -> Result<Value, Failure> {
    let head = &bytes[..bytes.len().min(lingot_ext::FILE_NAME_LINE_MAX + 1)];
    let Some(cut) = head.iter().position(|b| *b == b'\n') else {
        // Rapport n° 63, m1 : un nom trop long n'est pas un nom absent.
        return Err(failed(&format!(
            "the `file` result has no line feed in its first {} bytes: return the file name (1024 characters are kept), a line feed, then the content",
            lingot_ext::FILE_NAME_LINE_MAX
        )));
    };
    let Ok(name) = std::str::from_utf8(&bytes[..cut]) else {
        return Err(failed("the name line of the `file` result is not valid UTF-8"));
    };
    let name = lingot_store::value::clean_file_name(name.trim_end_matches('\r'));
    if name.is_empty() {
        return Err(failed(
            "the name line of the `file` result is empty once cleaned: return a file name such as `report.csv`",
        ));
    }
    let content = &bytes[cut + 1..];
    if content.is_empty() {
        return Err(failed("the `file` result has no content after its name line"));
    }
    if content.len() > func.file_bytes {
        return Err(Failure::TooCostly(Over::Result(content.len())));
    }
    Ok(Value::File(Box::new(lingot_store::value::FileValue::received(
        &name, content,
    ))))
}

fn convert(func: &ExtFn, ret: Ret) -> Result<Value, Failure> {
    Ok(match (func.ret, ret) {
        (ColType::Int | ColType::Decimal(_), Ret::Int(n)) => Value::Int(n),
        (ColType::Bool, Ret::Bool(b)) => Value::Bool(b),
        (ColType::Text | ColType::Json | ColType::File, Ret::Bytes(None)) => Value::Null,
        (ColType::File, Ret::Bytes(Some(bytes))) => file_result(func, bytes)?,
        (ColType::Text, Ret::Bytes(Some(bytes))) => match String::from_utf8(bytes) {
            Ok(t) => Value::Text(t.into()),
            Err(_) => return Err(failed("the `text` result is not valid UTF-8")),
        },
        (ColType::Json, Ret::Bytes(Some(bytes))) => {
            // Même contrôle qu'un `json` reçu d'un appelant : valide, sans
            // clé en double, dans la taille d'un document. Le document
            // `null` est la valeur nulle.
            match std::str::from_utf8(&bytes)
                .map_err(|_| None)
                .and_then(|t| lingot_syntax::json::canonical_sized(t, func.json_bytes))
            {
                Ok(doc) if doc == "null" => Value::Null,
                Ok(doc) => Value::Text(doc.into()),
                // Rapport n° 63, m4 : un document valide et trop grand est
                // une borne passée (400), pas une faute du module (500).
                Err(Some(len)) => return Err(Failure::TooCostly(Over::Result(len))),
                Err(None) => {
                    // Rapport n° 61, m8 : la profondeur est une des causes.
                    return Err(failed(&format!(
                        "the `json` result is not a valid document (RFC 8259, no duplicate key, {} bytes at most, {} levels of nesting at most)",
                        func.json_bytes,
                        lingot_syntax::json::MAX_DEPTH
                    )));
                }
            }
        }
        _ => return Err(failed("the result has another type than declared")),
    })
}

// ---------------------------------------------------------------------
// Appel par ligne dans la projection d'une vue (13 décembre 2026).
//
// `select f(x.col, :p) as nom from ...` : un appel par ligne **rendue**.
// `Exec::query` évalue les arguments en lisant la ligne et n'appelle
// qu'après le tri, `limit` et la page. Chaque appel a son instance neuve :
// rien d'une ligne ne passe à la suivante, ni d'un appelant à l'autre.
//
// Trois bornes, toutes en carburant (une unité par instruction, la même
// sur toute machine ; plus, par appel, le forfait de son instance,
// `Module::instance_fuel`) :
//
// - **la lecture** : `[extensions] view_fuel` pour tous les appels d'une
//   lecture de vue. Au-delà : `too_costly`, la lecture entière échoue ;
// - **la requête d'export** : un `download ... as csv` lit la vue par
//   paquets ; tous partagent `[extensions] fuel`, la borne d'une action ;
// - **l'appelant** : ce qu'il lui reste de son débit de la minute
//   (`budgets_per_minute`). À zéro : `extension_rate_limited`.
//
// Le serveur donne les deux dernières par `metered`, autour de la lecture
// (synchrone, sur un seul fil) ; sans lui (essais, `lingot` en ligne de
// commande), seule la borne de la lecture vaut.

/// Le compte d'un appelant pendant une lecture.
#[derive(Clone, Copy, Debug)]
struct Meter {
    caller_left: u64,
    /// Carburant de la requête entière, à la place de `view_fuel` par
    /// lecture : (reste, total).
    request: Option<(u64, u64)>,
    spent: u64,
    calls: u64,
}

thread_local! {
    static METER: std::cell::Cell<Option<Meter>> = const { std::cell::Cell::new(None) };
    static ADMIT: std::cell::RefCell<Option<Admission>> = const { std::cell::RefCell::new(None) };
}

/// La porte que le serveur met devant les appels par ligne d'une lecture
/// (rapport n° 68, M2) : appelée une fois, juste avant le premier appel de
/// la lecture (après la règle d'accès, le tri et la page : une lecture
/// refusée ou vide n'attend rien). Elle rend une place, tenue jusqu'à la fin
/// de la lecture, ou le code du refus.
pub type Admit = std::sync::Arc<dyn Fn() -> Result<Box<dyn std::any::Any>, &'static str>>;

enum Admission {
    /// Pas encore d'appel dans cette lecture.
    Asked(Admit),
    /// La place tenue.
    Held(#[allow(dead_code)] Box<dyn std::any::Any>),
    Refused(&'static str),
}

/// Prend la place de la lecture au premier appel ; rend le code du refus.
fn admitted() -> Result<(), &'static str> {
    ADMIT.with_borrow_mut(|a| match a.take() {
        None => Ok(()),
        Some(Admission::Asked(ask)) => match ask() {
            Ok(held) => {
                *a = Some(Admission::Held(held));
                Ok(())
            }
            Err(code) => {
                *a = Some(Admission::Refused(code));
                Err(code)
            }
        },
        Some(Admission::Refused(code)) => {
            *a = Some(Admission::Refused(code));
            Err(code)
        }
        held => {
            *a = held;
            Ok(())
        }
    })
}

/// Ce que les lectures faites sous `metered` ont coûté en appels par ligne.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metered {
    /// Carburant dépensé ; la borne entière dès qu'un appel a échoué.
    pub fuel: u64,
    /// Appels faits.
    pub calls: u64,
}

/// Exécute `f`, des lectures de vues synchrones, sous le compte d'un
/// appelant : `caller_left` unités de carburant lui restent pour la minute
/// (`u64::MAX` : l'opérateur, sans débit). `request_fuel` : la requête
/// entière partage ce carburant, à la place de `view_fuel` par lecture
/// (export en plusieurs paquets ; l'appelant du serveur garde le reste
/// d'un paquet à l'autre). Rend ce que les appels ont coûté.
pub fn metered<T>(caller_left: u64, request_fuel: Option<(u64, u64)>, f: impl FnOnce() -> T) -> (T, Metered) {
    metered_behind(caller_left, request_fuel, None, f)
}

/// Comme `metered`, les appels derrière la porte `admit` (rapport n° 68,
/// M2) : la part des fils du serveur que les lectures à appels tiennent.
pub fn metered_behind<T>(
    caller_left: u64,
    request_fuel: Option<(u64, u64)>,
    admit: Option<Admit>,
    f: impl FnOnce() -> T,
) -> (T, Metered) {
    let outer_admit = ADMIT.replace(admit.map(Admission::Asked));
    let outer = METER.replace(Some(Meter {
        caller_left,
        request: request_fuel,
        spent: 0,
        calls: 0,
    }));
    let out = f();
    // La place est rendue ici, la lecture finie.
    drop(ADMIT.replace(outer_admit));
    let done = METER.replace(outer);
    let m = done.map_or(Metered::default(), |m| Metered {
        fuel: m.spent,
        calls: m.calls,
    });
    (out, m)
}

/// Un appel par ligne. `read_left` : ce qu'il reste de `view_fuel` à cette
/// lecture (`None` : rien encore dépensé). Un argument `null` : `null`,
/// sans appel. Toute autre issue qu'une valeur arrête la lecture entière :
/// une page ne porte jamais une colonne à moitié calculée.
pub(crate) fn view_call(
    func: &ExtFn,
    args: &[Value],
    read_left: &std::cell::Cell<Option<u64>>,
) -> Result<Value, ExecError> {
    if args.iter().any(|v| matches!(v, Value::Null)) {
        return Ok(Value::Null);
    }
    let meter = METER.get();
    let request = meter.and_then(|m| m.request);
    let own = match request {
        Some((left, _)) => left,
        None => read_left.get().unwrap_or(func.view_fuel),
    };
    let caller = meter.map_or(u64::MAX, |m| m.caller_left);
    // Ce que l'échec coûte à l'appelant : tout ce qui restait à la lecture.
    let fail = |e: ExecError| {
        read_left.set(Some(0));
        METER.set(meter.map(|m| Meter {
            caller_left: m.caller_left.saturating_sub(own),
            request: m.request.map(|(_, total)| (0, total)),
            spent: m.spent.saturating_add(own.min(m.caller_left)),
            ..m
        }));
        Err(e)
    };
    if caller == 0 {
        return Err(ExecError::Failed("extension_rate_limited".into()));
    }
    // La part des fils du serveur : une lecture qui a trop attendu sa place
    // n'appelle pas, et ne coûte rien à l'appelant.
    if let Err(code) = admitted() {
        return Err(ExecError::Failed(code.into()));
    }
    // Le forfait de l'instance : le temps de la créer, que l'interpréteur
    // ne compte pas (`Module::instance_fuel`).
    let base = func.module.instance_fuel();
    let spent_bound = || {
        let (key, units, cap, what) = match request {
            Some((_, total)) => ("fuel", total, lingot_ext::caps::FUEL.1, "export"),
            None => (
                "view_fuel",
                func.view_fuel,
                lingot_ext::caps::VIEW_FUEL.1,
                "read of the view",
            ),
        };
        let why = format!(
            "lingot: too_costly: the calls of `{}` (ext/{}) for this {what} spent `[extensions] {key}` ({units} units): raise `{key}` in lingot.toml (at most {cap}), render fewer rows, or compute the value once in an action and store it in a column",
            func.name, func.module_name
        );
        eprintln!("{why}");
        ExecError::Bound("too_costly", why)
    };
    if own.min(caller) <= base {
        return fail(if caller < own {
            ExecError::Failed("extension_rate_limited".into())
        } else {
            spent_bound()
        });
    }
    match call(func, args, own.min(caller) - base) {
        Ok((v, used)) => {
            let used = used + base;
            if request.is_none() {
                read_left.set(Some(own - used));
            }
            METER.set(meter.map(|m| Meter {
                caller_left: m.caller_left.saturating_sub(used),
                request: m.request.map(|(left, total)| (left.saturating_sub(used), total)),
                spent: m.spent.saturating_add(used),
                calls: m.calls + 1,
            }));
            Ok(v)
        }
        // Le débit de l'appelant a cédé avant la borne de la lecture.
        Err(Failure::TooCostly(Over::Fuel)) if caller < own => fail(ExecError::Failed("extension_rate_limited".into())),
        Err(Failure::TooCostly(Over::Fuel)) => fail(spent_bound()),
        Err(Failure::TooCostly(bound)) => {
            let why = format!(
                "lingot: too_costly: extension function `{}` (ext/{}), called by a view: {}",
                func.name,
                func.module_name,
                bound.why(func, false)
            );
            eprintln!("{why}");
            fail(ExecError::Bound("too_costly", why))
        }
        Err(Failure::Failed(why)) => {
            eprintln!(
                "lingot: view: extension function {} (ext/{}) failed: {why}",
                func.name, func.module_name
            );
            fail(ExecError::Failed("extension_failed".into()))
        }
    }
}

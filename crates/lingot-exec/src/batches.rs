//! Écritures par lots (`in batches`).
//!
//! Une instruction `in batches` exécute son premier lot dans l'action. S'il
//! reste des lignes, elle inscrit un travail dans la transaction de l'action,
//! au curseur atteint. Après la validation, le serveur exécute le travail lot
//! par lot ; une transaction du fil d'écriture porte les lots de plusieurs
//! exécutions tant que leur total tient dans les bornes d'un lot, et les
//! écritures ordinaires passent entre deux de ces transactions.
//!
//! Deux arbres : `batches` (identifiant croissant -> travail, curseur
//! compris) et `batches/queue` (exécution, identifiant) pour les seuls
//! travaux en attente. Trois compteurs par état vivent dans `meta`.
//!
//! Règles tenues ici :
//! - le travail garde, par nom, les paramètres et les variables `let` que
//!   l'instruction lit, l'utilisateur et l'heure de l'action : chaque lot
//!   voit les mêmes valeurs, `now()` compris ;
//! - le curseur (clé d'index de la table menante) est écrit dans la
//!   transaction du lot : après un arrêt, le travail reprend au lot suivant,
//!   et aucune ligne n'est traitée deux fois ;
//! - les travaux d'une même exécution d'action avancent dans l'ordre de leurs
//!   instructions, l'un après la fin de l'autre ;
//! - une ligne refusée défait le lot en cours, clôt le travail et les
//!   suivants de son exécution (`failed`, avec le code) ; les lots déjà
//!   validés restent ;
//! - un travail dont l'instruction n'est plus celle du programme (empreinte
//!   différente) est clos sans être exécuté.

use crate::action::write_whole;
use crate::eval::{Exec, ExecError, Slots};
use crate::jobs::{self, Cursor, State, Stored, put_stored, put_text, read_u64};
use lingot_check::ir::*;
use lingot_store::schema::{TREE_BATCHES, TREE_BATCHES_QUEUE, TREE_META};
use lingot_store::{Reader, StoreError, WriteTx};
use std::cell::Cell;
use std::ops::Bound;
use std::time::{Duration, Instant};

/// Code d'un travail dont l'action ou l'instruction n'existe plus telle
/// qu'elle était quand il a été inscrit.
pub const NO_LONGER_DECLARED: &str = "no longer declared";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchJob {
    pub id: u64,
    /// Exécution d'action qui l'a inscrit : l'identifiant de son premier
    /// travail.
    pub run: u64,
    pub action: String,
    /// Rang de l'instruction dans l'action.
    pub stmt: u32,
    /// `insert into feed`, pour l'opérateur.
    pub label: String,
    /// Empreinte de l'instruction compilée.
    pub print: u128,
    pub user: Option<u64>,
    /// L'action s'exécutait pour l'opérateur ou le planificateur.
    pub operator: bool,
    /// Heure de l'action : `now()` et `today()` de tous les lots.
    pub now: i64,
    /// Nom de chaque valeur gardée, dans l'ordre de `values`.
    pub names: Vec<String>,
    pub values: Vec<Stored>,
    pub state: State,
    /// Clé d'index de la dernière ligne parcourue ; vide avant le premier lot.
    pub cursor: Vec<u8>,
    /// Lignes écrites (créées, modifiées ou supprimées).
    pub rows: u64,
    /// Lots validés.
    pub batches: u32,
    /// Code de l'erreur d'un travail `failed`.
    pub error: String,
    /// Instant où le travail a quitté l'état `pending` ; 0 avant.
    pub finished_at: i64,
}

const VERSION: u8 = 1;

impl BatchJob {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![VERSION, self.state.code(), u8::from(self.operator)];
        out.extend_from_slice(&self.run.to_le_bytes());
        out.extend_from_slice(&self.stmt.to_le_bytes());
        out.extend_from_slice(&self.print.to_le_bytes());
        // 0 : sans utilisateur (un identifiant de ligne n'est jamais nul).
        out.extend_from_slice(&self.user.unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&self.now.to_le_bytes());
        out.extend_from_slice(&self.rows.to_le_bytes());
        out.extend_from_slice(&self.batches.to_le_bytes());
        out.extend_from_slice(&self.finished_at.to_le_bytes());
        put_text(&mut out, &self.action);
        put_text(&mut out, &self.label);
        put_text(&mut out, &self.error);
        out.extend_from_slice(&(self.cursor.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.cursor);
        out.extend_from_slice(&(self.values.len() as u16).to_le_bytes());
        for (name, value) in self.names.iter().zip(&self.values) {
            put_text(&mut out, name);
            put_stored(&mut out, value);
        }
        out
    }

    /// `None` si les octets ne sont pas un travail de cette version.
    pub fn decode(id: u64, bytes: &[u8]) -> Option<BatchJob> {
        let mut c = Cursor(bytes);
        if c.u8()? != VERSION {
            return None;
        }
        let state = State::from_code(c.u8()?)?;
        let operator = match c.u8()? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let run = c.i64()? as u64;
        let stmt = c.u32()?;
        let print = u128::from_le_bytes(c.take(16)?.try_into().ok()?);
        let user = Some(c.i64()? as u64).filter(|u| *u != 0);
        let now = c.i64()?;
        let rows = c.i64()? as u64;
        let batches = c.u32()?;
        let finished_at = c.i64()?;
        let action = c.text()?;
        let label = c.text()?;
        let error = c.text()?;
        let n = c.u32()? as usize;
        let cursor = c.take(n)?.to_vec();
        let n = c.u16()? as usize;
        let (mut names, mut values) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for _ in 0..n {
            names.push(c.text()?);
            values.push(c.stored()?);
        }
        c.0.is_empty().then_some(BatchJob {
            id,
            run,
            action,
            stmt,
            label,
            print,
            user,
            operator,
            now,
            names,
            values,
            state,
            cursor,
            rows,
            batches,
            error,
            finished_at,
        })
    }
}

fn counter(state: State) -> &'static [u8] {
    match state {
        State::Pending => b"batches:pending",
        State::Done => b"batches:done",
        State::Failed => b"batches:failed",
    }
}

fn bump(w: &WriteTx, state: State, by: i64) -> Result<(), StoreError> {
    let n = read_u64(w, counter(state))?;
    w.put(TREE_META, counter(state), &n.saturating_add_signed(by).to_le_bytes())
}

fn queue_key(run: u64, id: u64) -> [u8; 16] {
    let mut k = [0u8; 16];
    k[..8].copy_from_slice(&run.to_be_bytes());
    k[8..].copy_from_slice(&id.to_be_bytes());
    k
}

fn queue_entry(k: &[u8]) -> Option<(u64, u64)> {
    let run = <[u8; 8]>::try_from(k.get(..8)?).ok()?;
    let id = <[u8; 8]>::try_from(k.get(8..16)?).ok()?;
    (k.len() == 16).then_some((u64::from_be_bytes(run), u64::from_be_bytes(id)))
}

/// Écrit un travail. `old` : son état précédent, `None` pour un nouveau.
/// Tient la file et les compteurs d'accord avec lui.
fn save(w: &WriteTx, old: Option<State>, new: &BatchJob) -> Result<(), StoreError> {
    if old != Some(new.state) {
        if let Some(old) = old {
            bump(w, old, -1)?;
        }
        bump(w, new.state, 1)?;
        match new.state {
            State::Pending => w.put(TREE_BATCHES_QUEUE, &queue_key(new.run, new.id), &[])?,
            _ => {
                w.del(TREE_BATCHES_QUEUE, &queue_key(new.run, new.id))?;
            }
        }
    }
    w.put(TREE_BATCHES, &new.id.to_be_bytes(), &new.encode())
}

/// Travaux en attente.
pub fn pending(r: &impl Reader) -> Result<u64, StoreError> {
    read_u64(r, counter(State::Pending))
}

/// Inscrit le travail de l'instruction `si` de `action`, dans la transaction
/// de l'action. `values` : paramètres et variables de l'action à cet endroit.
/// `run` : l'exécution à laquelle il s'ajoute, `None` pour la commencer.
/// `start` : ce que le premier lot, exécuté dans l'action, a déjà fait.
/// Rend son identifiant.
#[allow(clippy::too_many_arguments)]
pub fn enqueue(
    w: &WriteTx,
    schema: &Schema,
    action: &Action,
    si: usize,
    batch: &Batch,
    values: &[Value],
    user: Option<u64>,
    operator: bool,
    now: i64,
    run: Option<u64>,
    start: Start,
) -> Result<u64, ExecError> {
    // Une file ne grossit pas sans borne : au-delà, l'action échoue en
    // entier, et l'appelant réessaie plus tard.
    if pending(w)? >= BATCHES_PENDING_MAX {
        return Err(ExecError::Failed("batches_backlog".into()));
    }
    let enums = schema.enum_values();
    let (mut names, mut kept) = (Vec::new(), Vec::new());
    for i in &batch.reads {
        // Par nom, jamais par position. Un fichier ne se garde pas : le
        // compilateur le refuse déjà.
        let stored = action
            .value_def(*i)
            .zip(values.get(*i))
            .and_then(|(def, v)| Some((def.name.clone(), jobs::stored(v, def.ty, &enums)?)));
        let Some((name, value)) = stored else {
            return Err(ExecError::Failed("invalid_param".into()));
        };
        names.push(name);
        kept.push(value);
    }
    let id = read_u64(w, b"seq:batches")?.max(1);
    w.put(TREE_META, b"seq:batches", &(id + 1).to_le_bytes())?;
    let job = BatchJob {
        id,
        run: run.unwrap_or(id),
        action: action.name.clone(),
        stmt: si as u32,
        label: action.stmts[si].write_label(schema).unwrap_or_default(),
        print: batch.print,
        user,
        operator,
        now,
        names,
        values: kept,
        state: State::Pending,
        cursor: start.cursor,
        rows: start.rows,
        batches: start.batches,
        error: String::new(),
        finished_at: 0,
    };
    save(w, None, &job)?;
    Ok(id)
}

/// Avancement d'un travail à son inscription.
#[derive(Clone, Debug, Default)]
pub struct Start {
    pub cursor: Vec<u8>,
    pub rows: u64,
    pub batches: u32,
}

/// Le premier lot d'une instruction `in batches`, dans la transaction de
/// l'action : rend (lignes écrites, curseur, fini).
pub(crate) fn first_batch(
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    stmt: &CStmt,
) -> Result<(u64, Vec<u8>, bool), ExecError> {
    run_batch(ex, s, stmt, &[], Limits::default()).map(|(rows, cursor, finished, _)| (rows, cursor, finished))
}

pub fn load(r: &impl Reader, id: u64) -> Result<Option<BatchJob>, StoreError> {
    let mut buf = Vec::new();
    Ok(match r.get(TREE_BATCHES, &id.to_be_bytes(), &mut buf)? {
        true => BatchJob::decode(id, &buf),
        false => None,
    })
}

fn first_from(r: &impl Reader, lo: Bound<&[u8]>) -> Result<Option<(u64, u64)>, StoreError> {
    let mut found = None;
    r.scan(TREE_BATCHES_QUEUE, lo, Bound::Unbounded, &mut |k, _| {
        found = queue_entry(k);
        // Une clé illisible est sautée.
        Ok(found.is_none())
    })?;
    Ok(found)
}

/// Le travail qui avance maintenant : le premier de l'exécution qui suit
/// `after_run`, en revenant au début après la dernière. À tour de rôle entre
/// les exécutions, un lot chacune : une diffusion énorme ne retarde pas une
/// petite. Rend (exécution, travail).
pub fn next(r: &impl Reader, after_run: u64) -> Result<Option<(u64, u64)>, StoreError> {
    let from = queue_key(after_run, u64::MAX);
    Ok(match first_from(r, Bound::Excluded(&from))? {
        Some(found) => Some(found),
        None => first_from(r, Bound::Unbounded)?,
    })
}

/// Clôt en échec le travail `job` et ceux qui le suivent dans son exécution :
/// les instructions d'une action s'exécutent dans l'ordre, ou pas du tout.
fn fail_run(w: &WriteTx, job: &BatchJob, code: &str, now: i64) -> Result<(), StoreError> {
    let mut ids = Vec::new();
    let (lo, hi) = (queue_key(job.run, job.id), queue_key(job.run, u64::MAX));
    w.scan(
        TREE_BATCHES_QUEUE,
        Bound::Included(&lo),
        Bound::Included(&hi),
        &mut |k, _| {
            ids.extend(queue_entry(k).map(|e| e.1));
            Ok(true)
        },
    )?;
    for id in ids {
        match if id == job.id { Some(job.clone()) } else { load(w, id)? } {
            Some(mut j) => {
                let old = j.state;
                j.state = State::Failed;
                j.error = code.to_string();
                j.finished_at = now;
                save(w, Some(old), &j)?;
            }
            // Entrée sans travail lisible : retirée de la file.
            None => {
                w.del(TREE_BATCHES_QUEUE, &queue_key(job.run, id))?;
            }
        }
    }
    Ok(())
}

/// Bornes d'un lot.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Lignes de la table menante parcourues au plus.
    pub rows: u64,
    /// Durée après laquelle le lot s'arrête.
    pub time: Duration,
    /// Lignes parcourues entre deux regards sur l'horloge.
    pub chunk: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            rows: BATCH_ROWS,
            time: Duration::from_micros(BATCH_MICROS),
            chunk: BATCH_CHUNK_ROWS,
        }
    }
}

/// Ce qu'un lot a fait.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    /// État du travail après le lot ; `None` : il n'y avait rien à faire
    /// (travail absent, déjà clos, ou précédé d'un autre dans son exécution).
    pub state: Option<State>,
    /// Lignes écrites par ce lot.
    pub rows: u64,
    /// Lignes de la table menante parcourues par ce lot.
    pub walked: u64,
    /// Le lot a écrit dans les tables de l'application.
    pub changed: bool,
    /// Code de l'erreur qui a clos le travail.
    pub error: Option<String>,
    /// Action et instruction, pour le journal du serveur.
    pub label: String,
}

fn code_of(e: &ExecError) -> &str {
    match e {
        ExecError::Failed(c) => c,
        ExecError::BadCursor => "invalid_cursor",
        ExecError::Unauthenticated => "unauthenticated",
        ExecError::Forbidden => "forbidden",
        ExecError::NotFound => "not_found",
        ExecError::Store(_) => "internal",
    }
}

/// Les valeurs de l'action telles que le travail les a gardées : chacune à
/// son rang, retrouvée par son nom. `None` si l'une manque.
fn values_of(job: &BatchJob, action: &Action, batch: &Batch, enums: &[Vec<String>]) -> Option<Vec<Value>> {
    let mut out = vec![Value::Null; action.params.len() + action.nlets];
    for i in &batch.reads {
        let def = action.value_def(*i)?;
        let at = job.names.iter().position(|n| *n == def.name)?;
        *out.get_mut(*i)? = match (&job.values[at], def.ty) {
            (Stored::Null, _) => Value::Null,
            (Stored::Bool(b), _) => Value::Bool(*b),
            (Stored::Int(n), _) => Value::Int(*n),
            (Stored::Id(n), _) => Value::Id(*n),
            (Stored::Text(s), _) => Value::text(s),
            (Stored::Date(d), _) => Value::Date(*d),
            (Stored::Ts(t), _) => Value::Ts(*t),
            (Stored::Enum(s), ColType::Enum(e)) => {
                Value::Enum(enums.get(e as usize)?.iter().position(|x| x == s)? as u8)
            }
            (Stored::Enum(_), _) => return None,
        };
    }
    Some(out)
}

/// Un lot de l'instruction : rend (lignes écrites, nouveau curseur, fini,
/// lignes parcourues dans la table menante).
fn run_batch(
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    stmt: &CStmt,
    cursor: &[u8],
    limits: Limits,
) -> Result<(u64, Vec<u8>, bool, u64), ExecError> {
    let (CStmt::InsertSelect { query, .. } | CStmt::Update { query, .. } | CStmt::Delete { query, .. }) = stmt else {
        return Ok((0, Vec::new(), true, 0));
    };
    // Une ligne au plus : l'instruction entière, sans curseur.
    if query.page.is_none() {
        return Ok((write_whole(ex, s, stmt)?.unwrap_or(0), Vec::new(), true, 1));
    }
    let started = Instant::now();
    let mut cursor = cursor.to_vec();
    let (mut walked, mut written) = (0u64, 0u64);
    loop {
        let ask = limits.chunk.max(1).min(limits.rows.max(1) - walked);
        let from = (!cursor.is_empty()).then_some(cursor.as_slice());
        // Lire, puis écrire : un arbre ne se modifie pas pendant son parcours.
        let (read, wrote) = match stmt {
            CStmt::InsertSelect {
                table,
                defaults,
                on_conflict_nothing,
                ..
            } => {
                let mut rows = Vec::new();
                let read = ex.chunk(query, s, from, ask, &mut |ex, s| {
                    let mut row = Vec::with_capacity(query.project.len());
                    for e in &query.project {
                        row.push(ex.eval(e, s)?);
                    }
                    rows.push(row);
                    Ok(())
                })?;
                (
                    read,
                    crate::action::insert_rows(ex, s, *table, defaults, rows, *on_conflict_nothing)?,
                )
            }
            CStmt::Update { table, sets, .. } => {
                let slot = query.steps[0].slot;
                let mut ids = Vec::new();
                let read = ex.chunk(query, s, from, ask, &mut |_, s| {
                    ids.push(s.id(slot));
                    Ok(())
                })?;
                (read, crate::action::update_ids(ex, s, *table, slot, sets, ids)?)
            }
            CStmt::Delete { table, .. } => {
                let slot = query.steps[0].slot;
                let mut ids = Vec::new();
                let read = ex.chunk(query, s, from, ask, &mut |_, s| {
                    ids.push(s.id(slot));
                    Ok(())
                })?;
                (read, crate::action::delete_ids(ex, *table, ids)?)
            }
            _ => (0, 0),
        };
        written += wrote;
        walked += read;
        if read > 0 {
            cursor.clear();
            cursor.extend_from_slice(s.lead_key());
        }
        if read < ask {
            return Ok((written, cursor, true, walked));
        }
        if walked >= limits.rows || started.elapsed() >= limits.time {
            return Ok((written, cursor, false, walked));
        }
    }
}

/// Exécute un lot du travail `id` dans la transaction `w`, et y écrit son
/// avancement. `clock_now` : l'instant que voit la source, pour dater la
/// clôture. Une erreur de la base elle-même est rendue telle quelle : rien
/// n'est écrit, le travail reste en attente.
pub fn run_one(w: &WriteTx, program: &Program, id: u64, limits: Limits, clock_now: i64) -> Result<Progress, ExecError> {
    let Some(mut job) = load(w, id)?.filter(|j| j.state == State::Pending) else {
        return Ok(Progress::default());
    };
    let label = format!("action `{}`, `{}`", job.action, job.label);
    // Seul le premier travail de son exécution avance.
    let head = queue_key(job.run, 0);
    if first_from(w, Bound::Included(&head))? != Some((job.run, id)) {
        return Ok(Progress::default());
    }
    let failed = |w: &WriteTx, job: &BatchJob, code: &str| -> Result<Progress, ExecError> {
        fail_run(w, job, code, clock_now)?;
        Ok(Progress {
            state: Some(State::Failed),
            error: Some(code.to_string()),
            label: label.clone(),
            ..Default::default()
        })
    };
    let schema = &program.schema;
    let found = program.actions.iter().find(|a| a.name == job.action).and_then(|a| {
        let stmt = a.stmts.get(job.stmt as usize)?;
        let batch = stmt.batch().filter(|b| b.print == job.print)?;
        let values = values_of(&job, a, batch, &schema.enum_values())?;
        Some((a, stmt, values))
    });
    let Some((action, stmt, values)) = found else {
        return failed(w, &job, NO_LONGER_DECLARED);
    };
    let mark = w.mark();
    // `[server] max_rows_read` vaut pour ce lot.
    let spent = Cell::new(0u64);
    let ex = Exec::new(schema, w, &values, job.user, job.now)
        .as_operator(job.operator)
        .sharing(&spent);
    let mut s = Slots::new(action.nslots);
    match run_batch(&ex, &mut s, stmt, &job.cursor, limits) {
        Ok((rows, cursor, finished, walked)) => {
            let changed = w.mark() != mark;
            job.rows += rows;
            job.batches += 1;
            job.cursor = cursor;
            if finished {
                job.state = State::Done;
                job.finished_at = clock_now;
            }
            save(w, Some(State::Pending), &job)?;
            Ok(Progress {
                state: Some(job.state),
                rows,
                walked,
                changed,
                error: None,
                label,
            })
        }
        Err(ExecError::Store(e)) => Err(ExecError::Store(e)),
        Err(e) => {
            // Le lot en cours est défait ; les lots validés restent.
            w.rollback_to(mark)?;
            failed(w, &job, code_of(&e))
        }
    }
}

/// Ce qu'une transaction de lots a fait.
#[derive(Clone, Debug, Default)]
pub struct Group {
    /// Un lot par travail servi, dans l'ordre : (travail, ce qu'il a fait).
    pub done: Vec<(u64, Progress)>,
    /// Dernière exécution servie : le tour suivant part après elle.
    pub last_run: u64,
}

/// Exécute dans la transaction `w` un lot de chaque exécution en attente, à
/// tour de rôle à partir de celle qui suit `after_run`, tant que le total
/// tient dans `limits` : les bornes d'un lot valent pour la transaction
/// entière, donc une écriture ordinaire n'attend pas plus qu'avant. Un
/// travail compte pour une ligne au moins. Un travail qui échoue ne défait
/// que son propre lot ; les autres aboutissent.
pub fn run_group(
    w: &WriteTx,
    program: &Program,
    after_run: u64,
    limits: Limits,
    clock_now: i64,
) -> Result<Group, ExecError> {
    let started = Instant::now();
    let mut group = Group {
        done: Vec::new(),
        last_run: after_run,
    };
    let mut left = limits.rows.max(1);
    while let Some((run, id)) = next(w, group.last_run)? {
        let rest = Limits {
            rows: left,
            time: limits.time.saturating_sub(started.elapsed()),
            chunk: limits.chunk,
        };
        let mark = w.mark();
        match run_one(w, program, id, rest, clock_now) {
            Ok(p) => {
                // Entrée de file sans travail à faire avancer : retirée,
                // pour que le tour ne revienne pas sur elle sans fin.
                if p.state.is_none() {
                    w.del(TREE_BATCHES_QUEUE, &queue_key(run, id))?;
                }
                left = left.saturating_sub(p.walked.max(1));
                group.done.push((id, p));
                group.last_run = run;
            }
            // La base elle-même refuse : ce lot est défait, ceux d'avant
            // sont entiers et restent.
            Err(e) => {
                w.rollback_to(mark)?;
                if group.done.is_empty() {
                    return Err(e);
                }
                break;
            }
        }
        if left == 0 || started.elapsed() >= limits.time {
            break;
        }
    }
    Ok(group)
}

/// Nombre de travaux par état : en attente, finis, échoués.
pub fn counts(r: &impl Reader) -> Result<[u64; 3], StoreError> {
    Ok([
        read_u64(r, counter(State::Pending))?,
        read_u64(r, counter(State::Done))?,
        read_u64(r, counter(State::Failed))?,
    ])
}

/// Les `n` derniers travaux inscrits, le plus récent d'abord.
pub fn recent(r: &impl Reader, n: u64) -> Result<Vec<BatchJob>, StoreError> {
    let from = read_u64(r, b"seq:batches")?.saturating_sub(n);
    let mut out = Vec::new();
    r.scan(
        TREE_BATCHES,
        Bound::Included(&from.to_be_bytes()),
        Bound::Unbounded,
        &mut |k, v| {
            if let Ok(id) = <[u8; 8]>::try_from(k)
                && let Some(job) = BatchJob::decode(u64::from_be_bytes(id), v)
            {
                out.push(job);
            }
            Ok(true)
        },
    )?;
    out.reverse();
    Ok(out)
}

/// Supprime les travaux clos depuis plus de sept jours, `PURGE_MAX` au plus.
/// Rend le nombre supprimé.
pub fn purge(w: &WriteTx, now: i64) -> Result<usize, StoreError> {
    let cutoff = now.saturating_sub(jobs::KEEP_MICROS);
    let mut gone: Vec<(u64, State)> = Vec::new();
    let mut seen = 0usize;
    w.scan(TREE_BATCHES, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        seen += 1;
        if let Ok(id) = <[u8; 8]>::try_from(k)
            && let Some(job) = BatchJob::decode(u64::from_be_bytes(id), v)
            && job.state != State::Pending
            && job.finished_at <= cutoff
        {
            gone.push((job.id, job.state));
        }
        Ok(gone.len() < jobs::PURGE_MAX && seen < 10 * jobs::PURGE_MAX)
    })?;
    for (id, state) in &gone {
        w.del(TREE_BATCHES, &id.to_be_bytes())?;
        bump(w, *state, -1)?;
    }
    Ok(gone.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_job_survives_its_encoding() {
        let j = BatchJob {
            id: 9,
            run: 7,
            action: "publish".into(),
            stmt: 3,
            label: "insert into feed".into(),
            print: u128::MAX - 5,
            user: Some(42),
            operator: false,
            now: 1_700_000_000_000_000,
            names: vec!["post_id".into(), "color".into(), "note".into()],
            values: vec![Stored::Id(12), Stored::Enum("blue".into()), Stored::Null],
            state: State::Pending,
            cursor: vec![0, 1, 2, 255],
            rows: 2000,
            batches: 2,
            error: String::new(),
            finished_at: 0,
        };
        let bytes = j.encode();
        assert_eq!(BatchJob::decode(9, &bytes), Some(j.clone()));
        // Tronqué, allongé ou d'une autre version : refusé, jamais deviné.
        for cut in 0..bytes.len() {
            assert_eq!(BatchJob::decode(9, &bytes[..cut]), None, "cut at {cut}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(BatchJob::decode(9, &longer), None);
        let mut other = bytes;
        other[0] = 9;
        assert_eq!(BatchJob::decode(9, &other), None);
        // Sans utilisateur, pour l'opérateur.
        let op = BatchJob {
            user: None,
            operator: true,
            state: State::Failed,
            error: "foreign_key_violation".into(),
            finished_at: 5,
            ..j
        };
        assert_eq!(BatchJob::decode(9, &op.encode()), Some(op));
    }

    #[test]
    fn queue_keys_sort_by_run_then_job() {
        let mut keys = [
            queue_key(2, 5),
            queue_key(1, 9),
            queue_key(2, 3),
            queue_key(u64::MAX, 0),
        ];
        keys.sort();
        assert_eq!(
            keys,
            [
                queue_key(1, 9),
                queue_key(2, 3),
                queue_key(2, 5),
                queue_key(u64::MAX, 0)
            ]
        );
        assert_eq!(queue_entry(&queue_key(2, 5)), Some((2, 5)));
        assert_eq!(queue_entry(&[0; 15]), None);
    }
}

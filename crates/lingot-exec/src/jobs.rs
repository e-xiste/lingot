//! File durable des appels sortants. Un `perform` y inscrit un travail dans
//! la transaction de l'action ; le serveur le livre après la validation.
//!
//! Deux arbres : `jobs` (identifiant croissant -> travail) et `jobs/due`
//! (instant de la prochaine tentative, identifiant) pour les seuls travaux en
//! attente. Trois compteurs par état vivent dans `meta`. Toute écriture passe
//! par `save`, qui tient l'échéancier et les compteurs d'accord avec la file.
//!
//! Un travail garde les paramètres de l'effet, jamais un secret : les
//! en-têtes sont reconstruits à chaque tentative.

use crate::eval::ExecError;
use lingot_check::ir::{ColType, ParamDef, Value};
use lingot_store::schema::{TREE_JOBS, TREE_JOBS_BY_EFFECT, TREE_JOBS_DUE, TREE_META};
use lingot_store::{Reader, StoreError, WriteTx};
use std::ops::Bound;

/// Durée de garde d'un travail terminé, en microsecondes : sept jours.
pub const KEEP_MICROS: i64 = 7 * 86_400 * 1_000_000;
/// Travaux purgés au plus par passage.
pub const PURGE_MAX: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Pending,
    Done,
    Failed,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Pending => "pending",
            State::Done => "done",
            State::Failed => "failed",
        }
    }

    pub(crate) fn code(self) -> u8 {
        match self {
            State::Pending => 0,
            State::Done => 1,
            State::Failed => 2,
        }
    }

    pub(crate) fn from_code(code: u8) -> Option<State> {
        match code {
            0 => Some(State::Pending),
            1 => Some(State::Done),
            2 => Some(State::Failed),
            _ => None,
        }
    }

    fn counter(self) -> &'static [u8] {
        match self {
            State::Pending => b"jobs:pending",
            State::Done => b"jobs:done",
            State::Failed => b"jobs:failed",
        }
    }
}

/// Valeur d'un paramètre telle que la file la garde. Une énumération est
/// gardée par son nom : réordonner ses valeurs ne change pas un travail en
/// attente.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stored {
    Null,
    Bool(bool),
    Int(i64),
    Id(u64),
    Text(String),
    Date(i32),
    Ts(i64),
    Enum(String),
    /// Décimal : la valeur mise à l'échelle et son échelle, pour refuser un
    /// travail dont le paramètre a changé d'échelle depuis.
    Dec(i64, u8),
    /// Document `json`, sous sa forme compacte : distinct d'un texte, pour
    /// refuser un travail dont le paramètre a changé de type depuis
    /// (étiquette 9, format de données 2).
    Json(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    pub effect: String,
    pub params: Vec<Stored>,
    /// Noms des paramètres, dans l'ordre de `params`. Vide pour un travail
    /// inscrit avant qu'ils ne soient gardés : il est alors lu par position.
    pub names: Vec<String>,
    /// Tentatives faites.
    pub attempts: u32,
    /// Instant de la prochaine tentative (horloge de la source).
    pub next_at: i64,
    pub state: State,
    /// Dernier statut HTTP reçu ; 0 sans réponse.
    pub last_status: u16,
    pub created_at: i64,
    /// Instant où le travail a quitté l'état `pending` ; 0 avant.
    pub finished_at: i64,
    /// Compte (`session.user_id`) de l'action qui a fait `perform` ; `None`
    /// pour une action sans compte (planifiée, opérateur) et pour un travail
    /// inscrit avant que le compte ne soit gardé. Les travaux par lots que
    /// l'action `then` ou `else` inscrit sont rattachés à ce compte.
    pub user: Option<u64>,
}

/// Version 1 : sans les noms des paramètres. Version 2 : sans le compte.
const VERSION: u8 = 3;

pub(crate) struct Cursor<'a>(pub(crate) &'a [u8]);

impl Cursor<'_> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    pub(crate) fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    pub(crate) fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    pub(crate) fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub(crate) fn text(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    pub(crate) fn stored(&mut self) -> Option<Stored> {
        Some(match self.u8()? {
            0 => Stored::Null,
            1 => Stored::Bool(self.u8()? != 0),
            2 => Stored::Int(self.i64()?),
            3 => Stored::Id(self.i64()? as u64),
            4 => Stored::Text(self.text()?),
            5 => Stored::Date(i32::try_from(self.i64()?).ok()?),
            6 => Stored::Ts(self.i64()?),
            7 => Stored::Enum(self.text()?),
            8 => Stored::Dec(self.i64()?, self.u8()?),
            9 => Stored::Json(self.text()?),
            _ => return None,
        })
    }
}

pub(crate) fn put_text(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

pub(crate) fn put_stored(out: &mut Vec<u8>, p: &Stored) {
    match p {
        Stored::Null => out.push(0),
        Stored::Bool(b) => out.extend_from_slice(&[1, u8::from(*b)]),
        Stored::Int(n) => {
            out.push(2);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Stored::Id(n) => {
            out.push(3);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Stored::Text(s) => {
            out.push(4);
            put_text(out, s);
        }
        Stored::Date(d) => {
            out.push(5);
            out.extend_from_slice(&i64::from(*d).to_le_bytes());
        }
        Stored::Ts(t) => {
            out.push(6);
            out.extend_from_slice(&t.to_le_bytes());
        }
        Stored::Enum(s) => {
            out.push(7);
            put_text(out, s);
        }
        Stored::Dec(n, scale) => {
            out.push(8);
            out.extend_from_slice(&n.to_le_bytes());
            out.push(*scale);
        }
        Stored::Json(s) => {
            out.push(9);
            put_text(out, s);
        }
    }
}

impl Job {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![VERSION, self.state.code()];
        out.extend_from_slice(&self.attempts.to_le_bytes());
        out.extend_from_slice(&self.last_status.to_le_bytes());
        out.extend_from_slice(&self.next_at.to_le_bytes());
        out.extend_from_slice(&self.created_at.to_le_bytes());
        out.extend_from_slice(&self.finished_at.to_le_bytes());
        put_text(&mut out, &self.effect);
        out.extend_from_slice(&(self.params.len() as u16).to_le_bytes());
        for p in &self.params {
            put_stored(&mut out, p);
        }
        out.extend_from_slice(&(self.names.len() as u16).to_le_bytes());
        for n in &self.names {
            put_text(&mut out, n);
        }
        // 0 : sans compte (un identifiant de ligne n'est jamais nul).
        out.extend_from_slice(&self.user.unwrap_or(0).to_le_bytes());
        out
    }

    /// `None` si les octets ne sont pas un travail d'une version connue. Un
    /// travail des versions 1 et 2 se lit sans compte.
    pub fn decode(id: u64, bytes: &[u8]) -> Option<Job> {
        let mut c = Cursor(bytes);
        let version = c.u8()?;
        if !(1..=VERSION).contains(&version) {
            return None;
        }
        let state = match c.u8()? {
            0 => State::Pending,
            1 => State::Done,
            2 => State::Failed,
            _ => return None,
        };
        let attempts = c.u32()?;
        let last_status = c.u16()?;
        let next_at = c.i64()?;
        let created_at = c.i64()?;
        let finished_at = c.i64()?;
        let effect = c.text()?;
        let n = c.u16()? as usize;
        let mut params = Vec::with_capacity(n);
        for _ in 0..n {
            params.push(c.stored()?);
        }
        let mut names = Vec::new();
        if version >= 2 {
            for _ in 0..c.u16()? {
                names.push(c.text()?);
            }
        }
        let user = match version {
            1 | 2 => None,
            _ => Some(c.i64()? as u64).filter(|u| *u != 0),
        };
        c.0.is_empty().then_some(Job {
            id,
            effect,
            params,
            names,
            attempts,
            next_at,
            state,
            last_status,
            created_at,
            finished_at,
            user,
        })
    }

    /// Les paramètres, lus contre la déclaration courante de l'effet. `None`
    /// si elle a changé : autre nombre de paramètres, autre type, valeur
    /// d'énumération disparue, `null` là où il n'est plus admis.
    pub fn values(&self, params: &[ParamDef], enums: &[Vec<String>]) -> Option<Vec<Value>> {
        if params.len() != self.params.len() || (!self.names.is_empty() && self.names.len() != self.params.len()) {
            return None;
        }
        let mut out = Vec::with_capacity(params.len());
        for (i, def) in params.iter().enumerate() {
            // Par nom : des paramètres réordonnés gardent chacun sa valeur.
            let v = match self.names.is_empty() {
                true => &self.params[i],
                false => &self.params[self.names.iter().position(|n| *n == def.name)?],
            };
            out.push(match (v, def.ty) {
                (Stored::Null, _) if def.nullable => Value::Null,
                (Stored::Bool(b), ColType::Bool) => Value::Bool(*b),
                (Stored::Int(n), ColType::Int) => Value::Int(*n),
                (Stored::Dec(n, s), ColType::Decimal(d)) if *s == d => Value::Int(*n),
                (Stored::Id(n), ColType::Id) => Value::Id(*n),
                (Stored::Text(s), ColType::Text) => Value::text(s),
                (Stored::Json(s), ColType::Json) => Value::text(s),
                (Stored::Date(d), ColType::Date) => Value::Date(*d),
                (Stored::Ts(t), ColType::Timestamp) => Value::Ts(*t),
                (Stored::Enum(s), ColType::Enum(e)) => {
                    Value::Enum(enums.get(e as usize)?.iter().position(|x| x == s)? as u8)
                }
                _ => return None,
            });
        }
        Some(out)
    }
}

/// La forme gardée d'une valeur. `None` pour ce qu'un effet ne reçoit pas
/// (fichier, liste), que le compilateur refuse déjà.
pub fn stored(v: &Value, ty: ColType, enums: &[Vec<String>]) -> Option<Stored> {
    Some(match v {
        Value::Null => Stored::Null,
        Value::Bool(b) => Stored::Bool(*b),
        Value::Int(n) => match ty {
            ColType::Decimal(s) => Stored::Dec(*n, s),
            _ => Stored::Int(*n),
        },
        Value::Id(n) => Stored::Id(*n),
        Value::Text(s) => match ty {
            ColType::Json => Stored::Json(s.to_string()),
            _ => Stored::Text(s.to_string()),
        },
        Value::Date(d) => Stored::Date(*d),
        Value::Ts(t) => Stored::Ts(*t),
        Value::Enum(r) => match ty {
            ColType::Enum(e) => Stored::Enum(enums.get(e as usize)?.get(*r as usize)?.clone()),
            _ => return None,
        },
        Value::List(_) | Value::File(_) => return None,
    })
}

pub fn job_key(id: u64) -> [u8; 8] {
    id.to_be_bytes()
}

/// Clé de l'échéancier : l'instant (ordre des octets = ordre du temps), puis
/// l'identifiant.
fn due_key(at: i64, id: u64) -> [u8; 16] {
    let mut k = [0u8; 16];
    k[..8].copy_from_slice(&((at as u64) ^ (1 << 63)).to_be_bytes());
    k[8..].copy_from_slice(&id.to_be_bytes());
    k
}

pub(crate) fn read_u64(r: &impl Reader, key: &[u8]) -> Result<u64, StoreError> {
    let mut buf = Vec::new();
    Ok(match r.get(TREE_META, key, &mut buf)? {
        true => <[u8; 8]>::try_from(buf.as_slice()).map_or(0, u64::from_le_bytes),
        false => 0,
    })
}

fn bump(w: &WriteTx, state: State, by: i64) -> Result<(), StoreError> {
    let n = read_u64(w, state.counter())?;
    w.put(TREE_META, state.counter(), &n.saturating_add_signed(by).to_le_bytes())
}

/// Clé de l'échéancier par effet.
fn fair_key(effect: &str, at: i64, id: u64) -> Vec<u8> {
    let mut k = Vec::with_capacity(effect.len() + 17);
    k.extend_from_slice(effect.as_bytes());
    k.push(0);
    k.extend_from_slice(&due_key(at, id));
    k
}

fn pending_key(effect: &str) -> Vec<u8> {
    format!("jobs:pending:{effect}").into_bytes()
}

/// Travaux en attente d'un effet.
pub fn pending_of(r: &impl Reader, effect: &str) -> Result<u64, StoreError> {
    read_u64(r, &pending_key(effect))
}

fn bump_effect(w: &WriteTx, effect: &str, by: i64) -> Result<(), StoreError> {
    let key = pending_key(effect);
    let n = read_u64(w, &key)?.saturating_add_signed(by);
    match n {
        0 => w.del(TREE_META, &key).map(|_| ()),
        _ => w.put(TREE_META, &key, &n.to_le_bytes()),
    }
}

/// Écrit un travail. `old` : son état précédent, `None` pour un nouveau.
pub fn save(w: &WriteTx, old: Option<&Job>, new: &Job) -> Result<(), StoreError> {
    if let Some(old) = old
        && old.state == State::Pending
    {
        w.del(TREE_JOBS_BY_EFFECT, &fair_key(&old.effect, old.next_at, old.id))?;
        bump_effect(w, &old.effect, -1)?;
    }
    if new.state == State::Pending {
        w.put(TREE_JOBS_BY_EFFECT, &fair_key(&new.effect, new.next_at, new.id), &[])?;
        bump_effect(w, &new.effect, 1)?;
    }
    if let Some(old) = old {
        if old.state == State::Pending {
            w.del(TREE_JOBS_DUE, &due_key(old.next_at, old.id))?;
        }
        if old.state != new.state {
            bump(w, old.state, -1)?;
        }
    }
    if old.is_none_or(|o| o.state != new.state) {
        bump(w, new.state, 1)?;
    }
    if new.state == State::Pending {
        w.put(TREE_JOBS_DUE, &due_key(new.next_at, new.id), &[])?;
    }
    w.put(TREE_JOBS, &job_key(new.id), &new.encode())
}

/// Travaux en attente au plus par effet. Au-delà, `perform` fait échouer
/// l'action (`effects_backlog`) : une file ne grossit pas sans borne quand le
/// service d'en face ne répond plus, ou qu'un appelant la remplit.
pub const PENDING_MAX: u64 = 10_000;

/// Inscrit un travail, dû tout de suite. Rend son identifiant.
pub fn enqueue(w: &WriteTx, effect: &str, params: Vec<Stored>, now: i64) -> Result<u64, ExecError> {
    enqueue_named(w, effect, Vec::new(), params, now)
}

/// Comme `enqueue`, avec le nom de chaque paramètre.
pub fn enqueue_named(
    w: &WriteTx,
    effect: &str,
    names: Vec<String>,
    params: Vec<Stored>,
    now: i64,
) -> Result<u64, ExecError> {
    enqueue_for(w, effect, names, params, None, now)
}

/// Comme `enqueue_named`, pour le compte `user` : celui de l'action qui fait
/// `perform`, `None` si elle n'en a pas.
pub fn enqueue_for(
    w: &WriteTx,
    effect: &str,
    names: Vec<String>,
    params: Vec<Stored>,
    user: Option<u64>,
    now: i64,
) -> Result<u64, ExecError> {
    if pending_of(w, effect)? >= PENDING_MAX {
        return Err(ExecError::Failed("effects_backlog".into()));
    }
    let id = read_u64(w, b"seq:jobs")?.max(1);
    w.put(TREE_META, b"seq:jobs", &(id + 1).to_le_bytes())?;
    let job = Job {
        id,
        effect: effect.to_string(),
        params,
        names,
        attempts: 0,
        next_at: now,
        state: State::Pending,
        last_status: 0,
        created_at: now,
        finished_at: 0,
        user,
    };
    save(w, None, &job)?;
    Ok(id)
}

/// Retire de l'échéancier une entrée dont le travail manque ou ne se lit
/// plus : le livreur ne la reverra pas.
pub fn forget(w: &WriteTx, id: u64, at: i64) -> Result<(), StoreError> {
    w.del(TREE_JOBS_DUE, &due_key(at, id)).map(|_| ())
}

/// Comme `forget`, pour une entrée lue dans l'échéancier par effet.
pub fn forget_fair(w: &WriteTx, effect: &str, id: u64, at: i64) -> Result<(), StoreError> {
    if w.del(TREE_JOBS_BY_EFFECT, &fair_key(effect, at, id))? {
        bump_effect(w, effect, -1)?;
    }
    forget(w, id, at)
}

/// Un travail dû : identifiant, échéance, effet.
pub type DueJob = (u64, i64, String);

/// Les travaux dus à `now`, pris à tour de rôle entre les effets : `free` au
/// plus en tout, et pour chaque effet `cap_each` moins ceux que `busy` dit
/// déjà en cours. `skip` écarte les appels en cours. Rend aussi l'instant du
/// premier travail qui n'est pas encore dû. `reserve` places libres ne vont
/// qu'à un effet qui n'a aucun appel en cours : plusieurs effets engorgés ne
/// prennent pas tout à eux seuls.
pub fn due_fair(
    r: &impl Reader,
    now: i64,
    free: usize,
    reserve: usize,
    cap_each: usize,
    busy: &dyn Fn(&str) -> usize,
    skip: &dyn Fn(u64) -> bool,
) -> Result<(Vec<DueJob>, Option<i64>), StoreError> {
    // Les effets qui ont une entrée : on saute d'un nom au suivant.
    let mut effects: Vec<Vec<u8>> = Vec::new();
    let mut from: Option<Vec<u8>> = None;
    loop {
        let mut found: Option<Vec<u8>> = None;
        let lo = match &from {
            Some(k) => Bound::Included(k.as_slice()),
            None => Bound::Unbounded,
        };
        r.scan(TREE_JOBS_BY_EFFECT, lo, Bound::Unbounded, &mut |k, _| {
            found = k.iter().position(|b| *b == 0).map(|i| k[..i].to_vec());
            Ok(false)
        })?;
        let Some(name) = found else { break };
        let mut next = name.clone();
        next.push(1);
        from = Some(next);
        effects.push(name);
    }
    let mut later: Option<i64> = None;
    let mut queues: Vec<(bool, Vec<DueJob>)> = Vec::new();
    for name in &effects {
        let Ok(effect) = std::str::from_utf8(name) else {
            continue;
        };
        let already = busy(effect);
        let room = cap_each.saturating_sub(already).min(free);
        let (mut lo, mut hi) = (name.clone(), name.clone());
        lo.push(0);
        hi.push(1);
        let mut queue = Vec::new();
        r.scan(
            TREE_JOBS_BY_EFFECT,
            Bound::Included(lo.as_slice()),
            Bound::Excluded(hi.as_slice()),
            &mut |k, _| {
                let tail = &k[name.len() + 1..];
                let (Some(at), Some(id)) = (
                    tail.get(..8).and_then(|b| <[u8; 8]>::try_from(b).ok()),
                    tail.get(8..16).and_then(|b| <[u8; 8]>::try_from(b).ok()),
                ) else {
                    return Ok(true);
                };
                let at = (u64::from_be_bytes(at) ^ (1 << 63)) as i64;
                let id = u64::from_be_bytes(id);
                if at > now {
                    later = Some(later.map_or(at, |l| l.min(at)));
                    return Ok(false);
                }
                if queue.len() >= room {
                    return Ok(false);
                }
                if !skip(id) {
                    queue.push((id, at, effect.to_string()));
                }
                Ok(true)
            },
        )?;
        queue.reverse();
        queues.push((already > 0, queue));
    }
    let mut out = Vec::new();
    while out.len() < free {
        let before = out.len();
        for (running, q) in &mut queues {
            let open = match *running {
                true => free.saturating_sub(reserve),
                false => free,
            };
            if out.len() < open
                && let Some(j) = q.pop()
            {
                out.push(j);
                *running = true;
            }
        }
        if out.len() == before {
            break;
        }
    }
    Ok((out, later))
}

pub fn load(r: &impl Reader, id: u64) -> Result<Option<Job>, StoreError> {
    let mut buf = Vec::new();
    Ok(match r.get(TREE_JOBS, &job_key(id), &mut buf)? {
        true => Job::decode(id, &buf),
        false => None,
    })
}

/// Ce que rend `due` : (identifiant, échéance) des travaux dus, et l'instant
/// du premier qui ne l'est pas encore.
pub type Due = (Vec<(u64, i64)>, Option<i64>);

/// Les travaux en attente dus à `now`, les plus anciens d'abord, `limit` au
/// plus, sans ceux que `skip` écarte (appels en cours), chacun avec son
/// échéance. Rend aussi l'instant
/// du premier travail qui n'est pas encore dû.
pub fn due(r: &impl Reader, now: i64, limit: usize, skip: &dyn Fn(u64) -> bool) -> Result<Due, StoreError> {
    let mut ids = Vec::new();
    let mut later = None;
    r.scan(TREE_JOBS_DUE, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
        if k.len() != 16 {
            return Ok(true);
        }
        let (Ok(at), Ok(id)) = (<[u8; 8]>::try_from(&k[..8]), <[u8; 8]>::try_from(&k[8..])) else {
            return Ok(true);
        };
        let at = (u64::from_be_bytes(at) ^ (1 << 63)) as i64;
        let id = u64::from_be_bytes(id);
        if at > now {
            later = Some(at);
            return Ok(false);
        }
        if ids.len() >= limit {
            return Ok(false);
        }
        if !skip(id) {
            ids.push((id, at));
        }
        Ok(true)
    })?;
    Ok((ids, later))
}

/// Nombre de travaux par état : en attente, livrés, échoués.
pub fn counts(r: &impl Reader) -> Result<[u64; 3], StoreError> {
    Ok([
        read_u64(r, State::Pending.counter())?,
        read_u64(r, State::Done.counter())?,
        read_u64(r, State::Failed.counter())?,
    ])
}

/// Les `n` derniers travaux inscrits, le plus récent d'abord.
pub fn recent(r: &impl Reader, n: u64) -> Result<Vec<Job>, StoreError> {
    let next = read_u64(r, b"seq:jobs")?;
    let from = next.saturating_sub(n);
    let mut out = Vec::new();
    r.scan(
        TREE_JOBS,
        Bound::Included(&job_key(from)),
        Bound::Unbounded,
        &mut |k, v| {
            if let Ok(id) = <[u8; 8]>::try_from(k)
                && let Some(job) = Job::decode(u64::from_be_bytes(id), v)
            {
                out.push(job);
            }
            Ok(true)
        },
    )?;
    out.reverse();
    Ok(out)
}

/// Supprime les travaux terminés depuis plus de sept jours, `PURGE_MAX` au
/// plus. Les travaux sont rangés par date d'inscription : la lecture s'arrête
/// au premier inscrit depuis moins de sept jours. Rend le nombre supprimé.
pub fn purge(w: &WriteTx, now: i64) -> Result<usize, StoreError> {
    let cutoff = now.saturating_sub(KEEP_MICROS);
    let mut gone: Vec<(u64, State)> = Vec::new();
    let mut seen = 0usize;
    w.scan(TREE_JOBS, Bound::Unbounded, Bound::Unbounded, &mut |k, v| {
        seen += 1;
        let Ok(id) = <[u8; 8]>::try_from(k) else {
            return Ok(true);
        };
        let id = u64::from_be_bytes(id);
        let Some(job) = Job::decode(id, v) else { return Ok(true) };
        if job.created_at > cutoff {
            return Ok(false);
        }
        if job.state != State::Pending && job.finished_at <= cutoff {
            gone.push((id, job.state));
        }
        Ok(gone.len() < PURGE_MAX && seen < 10 * PURGE_MAX)
    })?;
    for (id, state) in &gone {
        w.del(TREE_JOBS, &job_key(*id))?;
        bump(w, *state, -1)?;
    }
    Ok(gone.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job() -> Job {
        Job {
            id: 7,
            effect: "send_mail".into(),
            params: vec![
                Stored::Null,
                Stored::Bool(true),
                Stored::Int(-5),
                Stored::Id(u64::MAX),
                Stored::Text("é\n\"x\"".into()),
                Stored::Date(-3),
                Stored::Ts(1_700_000_000_000_000),
                Stored::Enum("blue".into()),
            ],
            names: Vec::new(),
            attempts: 3,
            next_at: -12,
            state: State::Failed,
            last_status: 503,
            created_at: 99,
            finished_at: 100,
            user: None,
        }
    }

    /// Rapport n° 23, C.1 : le travail garde le compte de l'action qui a
    /// fait `perform` ; un travail des versions 1 et 2 se lit, sans compte.
    #[test]
    fn the_account_is_kept_and_older_jobs_are_read_without_one() {
        let mut j = job();
        j.names = (0..j.params.len()).map(|i| format!("p{i}")).collect();
        j.user = Some(42);
        let v3 = j.encode();
        assert_eq!(v3[0], 3);
        assert_eq!(Job::decode(7, &v3), Some(j.clone()));
        // Version 2 : les mêmes octets sans les 8 derniers (le compte).
        let mut v2 = v3[..v3.len() - 8].to_vec();
        v2[0] = 2;
        j.user = None;
        assert_eq!(Job::decode(7, &v2), Some(j.clone()));
        // Octets d'un travail de la version 2, tels qu'elle les écrivait :
        // état `pending`, 1 tentative, statut 503, trois instants, l'effet
        // `e`, un paramètre entier 5, son nom `n`.
        let mut old = vec![2u8, 0];
        old.extend_from_slice(&1u32.to_le_bytes());
        old.extend_from_slice(&503u16.to_le_bytes());
        for at in [10i64, 20, 0] {
            old.extend_from_slice(&at.to_le_bytes());
        }
        old.extend_from_slice(&[1, 0, 0, 0, b'e']);
        old.extend_from_slice(&[1, 0, 2]);
        old.extend_from_slice(&5i64.to_le_bytes());
        old.extend_from_slice(&[1, 0, 1, 0, 0, 0, b'n']);
        let read = Job::decode(3, &old).unwrap();
        assert_eq!((read.effect.as_str(), read.user, read.next_at), ("e", None, 10));
        assert_eq!(
            (read.params.clone(), read.names.clone()),
            (vec![Stored::Int(5)], vec!["n".to_string()])
        );
        // Version 1 : sans les noms non plus.
        let mut v1 = old[..old.len() - 7].to_vec();
        v1[0] = 1;
        let read = Job::decode(3, &v1).unwrap();
        assert_eq!(
            (read.user, read.names.len(), read.params),
            (None, 0, vec![Stored::Int(5)])
        );
        // Une version 3 sans son compte est tronquée : refusée.
        let mut cut = v3[..v3.len() - 8].to_vec();
        cut[0] = 3;
        assert_eq!(Job::decode(7, &cut), None);
    }

    #[test]
    fn a_job_survives_its_encoding() {
        let j = job();
        let bytes = j.encode();
        assert_eq!(Job::decode(7, &bytes), Some(j));
        // Tronqué, allongé ou d'une autre version : refusé, jamais deviné.
        for cut in 0..bytes.len() {
            assert_eq!(Job::decode(7, &bytes[..cut]), None, "cut at {cut}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert_eq!(Job::decode(7, &longer), None);
        let mut other = bytes;
        other[0] = 9;
        assert_eq!(Job::decode(7, &other), None);
    }

    #[test]
    fn parameters_are_read_against_the_current_declaration() {
        let def = |ty: ColType, nullable: bool| ParamDef {
            name: "p".into(),
            ty,
            required: !nullable,
            nullable,
            default: Value::Null,
        };
        let enums = vec![vec!["red".to_string(), "blue".to_string()]];
        let j = job();
        let defs = vec![
            def(ColType::Text, true),
            def(ColType::Bool, false),
            def(ColType::Int, false),
            def(ColType::Id, false),
            def(ColType::Text, false),
            def(ColType::Date, false),
            def(ColType::Timestamp, false),
            def(ColType::Enum(0), false),
        ];
        let vals = j.values(&defs, &enums).unwrap();
        assert_eq!(vals[0], Value::Null);
        assert_eq!(vals[7], Value::Enum(1));
        // Et retour.
        let back: Vec<Stored> = vals
            .iter()
            .zip(&defs)
            .map(|(v, d)| stored(v, d.ty, &enums).unwrap())
            .collect();
        assert_eq!(back, j.params);
        // Un paramètre de moins, un type changé, une valeur d'énumération
        // disparue, un `null` qui n'est plus admis : le travail ne se lit plus.
        assert!(j.values(&defs[..7], &enums).is_none());
        let mut retyped = defs.clone();
        retyped[2] = def(ColType::Text, false);
        assert!(j.values(&retyped, &enums).is_none());
        assert!(j.values(&defs, &[vec!["red".to_string()]]).is_none());
        let mut strict = defs.clone();
        strict[0] = def(ColType::Text, false);
        assert!(j.values(&strict, &enums).is_none());
    }

    #[test]
    fn due_keys_sort_by_time_then_id() {
        let mut keys = [
            due_key(5, 2),
            due_key(-1, 9),
            due_key(5, 1),
            due_key(i64::MIN, 3),
            due_key(i64::MAX, 0),
        ];
        keys.sort();
        assert_eq!(
            keys,
            [
                due_key(i64::MIN, 3),
                due_key(-1, 9),
                due_key(5, 1),
                due_key(5, 2),
                due_key(i64::MAX, 0)
            ]
        );
    }

    fn def(name: &str, ty: ColType) -> ParamDef {
        ParamDef {
            name: name.into(),
            ty,
            required: true,
            nullable: false,
            default: Value::Null,
        }
    }

    /// Rapport n° 21 : des paramètres réordonnés gardent chacun sa valeur.
    #[test]
    fn parameters_are_read_by_name() {
        let mut j = job();
        j.params = vec![Stored::Text("alice@x.test".into()), Stored::Text("Bonjour".into())];
        j.names = vec!["to".into(), "subject".into()];
        let back = Job::decode(7, &j.encode()).unwrap();
        assert_eq!(back, j);
        let swapped = [def("subject", ColType::Text), def("to", ColType::Text)];
        assert_eq!(
            back.values(&swapped, &[]),
            Some(vec![Value::text("Bonjour"), Value::text("alice@x.test")])
        );
        // Un paramètre renommé ne se devine pas.
        let renamed = [def("to", ColType::Text), def("title", ColType::Text)];
        assert_eq!(back.values(&renamed, &[]), None);
        // Un travail d'avant les noms se lit par position.
        j.names.clear();
        assert_eq!(
            j.values(&swapped, &[]),
            Some(vec![Value::text("alice@x.test"), Value::text("Bonjour")])
        );
    }
}

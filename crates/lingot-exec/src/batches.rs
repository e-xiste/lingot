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
//! compris) et `batches/queue` (compte, exécution, identifiant) pour les
//! seuls travaux en attente. Trois compteurs par état vivent dans `meta`, et
//! un compteur de travaux en attente par compte.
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
//!   différente) est clos sans être exécuté ;
//! - une instruction ne traite que les lignes de sa table menante qui
//!   existaient quand elle a commencé (`BatchJob::bound`) : deux travaux qui
//!   écrivent chacun la table que l'autre lit finissent ;
//! - un compte n'a que `BATCHES_PENDING_PER_USER` travaux en attente, et le
//!   tour de rôle passe par compte avant de passer par exécution ;
//! - le compte d'un travail est celui de l'action ; pour la suite d'un effet
//!   (`then`, `else`), celui de l'action qui a fait `perform` ;
//! - la file pleine (`BATCHES_PENDING_MAX`) ne refuse que les comptes qui y
//!   ont déjà des travaux et les exécutions sans compte : un compte qui n'en
//!   a aucun inscrit encore `BATCHES_RESERVED_PER_RUN` travaux, jusqu'à
//!   `BATCHES_PENDING_HARD_MAX` en tout.

use crate::action::write_whole;
use crate::eval::{Exec, ExecError, Slots, check_policy};
use crate::jobs::{self, Cursor, State, Stored, put_stored, put_text, read_u64};
use lingot_check::ir::*;
use lingot_store::schema::{TREE_BATCHES, TREE_BATCHES_QUEUE, TREE_META};
use lingot_store::{Reader, StoreError, WriteTx};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::ops::Bound;
use std::time::{Duration, Instant};

/// Code d'un travail dont l'action ou l'instruction n'existe plus telle
/// qu'elle était quand il a été inscrit.
pub const NO_LONGER_DECLARED: &str = "no longer declared";
/// Code d'un travail dont la règle d'accès, rejugée avant un lot, ne tient
/// plus (rapport n° 35, M1).
pub const FORBIDDEN: &str = "forbidden";
/// Code d'un travail clos par l'opérateur.
pub const CANCELLED: &str = "cancelled by the operator";
/// Code d'un travail qui a parcouru plus de lignes que sa table menante n'en
/// a jamais compté : des lignes repassent sans cesse devant son curseur.
pub const RUNAWAY: &str = "walked more rows than the table ever held";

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
    /// Compte auquel le travail est rattaché : plafond, tour de rôle, clôture
    /// par l'opérateur. Pour une action ordinaire, son `session.user_id`, que
    /// les lots lisent aussi. Pour une exécution `operator`, les lots lisent
    /// `session.user_id` à `null`, et ce compte est `None`, sauf pour la
    /// suite d'un effet : celui de l'action qui a fait `perform`.
    pub user: Option<u64>,
    /// L'action s'exécutait pour l'opérateur ou le planificateur, ou comme
    /// suite d'un effet.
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
    /// Premier identifiant de la table menante que le travail ne traite pas :
    /// celui qu'elle allait attribuer quand l'instruction a commencé. Les
    /// lignes nées ensuite sont lues et écartées. 0 : pas encore fixée (le
    /// travail attend la fin d'une instruction qui le précède, ou vient
    /// d'une version qui ne la gardait pas) ; elle l'est à son premier lot.
    pub bound: u64,
    /// Lignes de la table menante parcourues par les lots hors de l'action.
    pub walked: u64,
}

const VERSION: u8 = 2;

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
        out.extend_from_slice(&self.bound.to_le_bytes());
        out.extend_from_slice(&self.walked.to_le_bytes());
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

    /// `None` si les octets ne sont pas un travail d'une version connue. La
    /// version 1 n'avait ni borne ni compte des lignes parcourues : un tel
    /// travail se lit avec les deux à zéro.
    pub fn decode(id: u64, bytes: &[u8]) -> Option<BatchJob> {
        let mut c = Cursor(bytes);
        let version = c.u8()?;
        if version != 1 && version != VERSION {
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
        let (bound, walked) = match version {
            1 => (0, 0),
            _ => (c.i64()? as u64, c.i64()? as u64),
        };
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
            bound,
            walked,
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

/// Préfixe des compteurs de travaux en attente par compte, dans `meta` ;
/// l'identifiant du compte suit, sur 8 octets gros-boutistes.
const USER_PENDING: &[u8] = b"batches:pending:";

fn user_key(user: u64) -> Vec<u8> {
    let mut k = USER_PENDING.to_vec();
    k.extend_from_slice(&user.to_be_bytes());
    k
}

/// Travaux en attente du compte `user`.
pub fn pending_of(r: &impl Reader, user: u64) -> Result<u64, StoreError> {
    read_u64(r, &user_key(user))
}

/// Tient le compteur du compte ; les exécutions sans compte n'en ont pas. Un
/// compteur nul est retiré : `meta` ne garde que les comptes qui attendent.
fn bump_user(w: &WriteTx, user: Option<u64>, by: i64) -> Result<(), StoreError> {
    let Some(user) = user else { return Ok(()) };
    let key = user_key(user);
    match read_u64(w, &key)?.saturating_add_signed(by) {
        0 => w.del(TREE_META, &key).map(|_| ()),
        n => w.put(TREE_META, &key, &n.to_le_bytes()),
    }
}

/// Les comptes qui ont le plus de travaux en attente, `n` au plus : (compte,
/// travaux), le plus chargé d'abord.
pub fn pending_by_user(r: &impl Reader, n: usize) -> Result<Vec<(u64, u64)>, StoreError> {
    let mut out = Vec::new();
    let end = lingot_store::prefix_end(USER_PENDING);
    let hi = match &end {
        Some(e) => Bound::Excluded(e.as_slice()),
        None => Bound::Unbounded,
    };
    r.scan(TREE_META, Bound::Included(USER_PENDING), hi, &mut |k, v| {
        if let (Some(Ok(user)), Ok(count)) = (
            k.strip_prefix(USER_PENDING).map(<[u8; 8]>::try_from),
            <[u8; 8]>::try_from(v),
        ) {
            out.push((u64::from_be_bytes(user), u64::from_le_bytes(count)));
        }
        Ok(true)
    })?;
    out.sort_by_key(|(user, count)| (std::cmp::Reverse(*count), *user));
    out.truncate(n);
    Ok(out)
}

/// Recompte les travaux en attente depuis la file, à l'ouverture de la base.
/// Les compteurs vivent dans `meta`, les travaux dans leurs arbres : un
/// binaire d'avant les lots vide ces arbres qu'il ne connaît pas et laisse
/// les compteurs, qui retenaient ensuite des places pour des travaux
/// disparus (contre-essai n° 25, C.1). La file ne tient que les travaux en
/// attente (20 000 au plus) : le parcours est court. N'écrit que ce qui
/// diffère.
pub fn recount_pending(w: &WriteTx) -> Result<(), StoreError> {
    let mut total = 0u64;
    let mut users: std::collections::BTreeMap<u64, u64> = std::collections::BTreeMap::new();
    w.scan(TREE_BATCHES_QUEUE, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
        if let Some(Ok(user)) = k.get(..8).map(<[u8; 8]>::try_from) {
            total += 1;
            let user = u64::from_be_bytes(user);
            if user != 0 {
                *users.entry(user).or_insert(0) += 1;
            }
        }
        Ok(true)
    })?;
    if pending(w)? != total {
        w.put(TREE_META, counter(State::Pending), &total.to_le_bytes())?;
    }
    // Tous les comptes : les travaux d'une file vidée n'ont plus de borne.
    for (user, held) in pending_by_user(w, usize::MAX)? {
        match users.remove(&user) {
            Some(n) if n == held => {}
            Some(n) => w.put(TREE_META, &user_key(user), &n.to_le_bytes())?,
            None => {
                w.del(TREE_META, &user_key(user))?;
            }
        }
    }
    for (user, n) in users {
        w.put(TREE_META, &user_key(user), &n.to_le_bytes())?;
    }
    Ok(())
}

/// Clé de la file : le compte (0 : sans compte), l'exécution, le travail.
/// Le tour passe d'un compte au suivant, puis, au sein d'un compte, d'une
/// exécution à la suivante.
fn queue_key(user: Option<u64>, run: u64, id: u64) -> [u8; 24] {
    let mut k = [0u8; 24];
    k[..8].copy_from_slice(&user.unwrap_or(0).to_be_bytes());
    k[8..16].copy_from_slice(&run.to_be_bytes());
    k[16..].copy_from_slice(&id.to_be_bytes());
    k
}

/// (compte, exécution, travail) d'une clé de la file.
fn queue_entry(k: &[u8]) -> Option<(u64, u64, u64)> {
    let part = |at: usize| Some(u64::from_be_bytes(<[u8; 8]>::try_from(k.get(at..at + 8)?).ok()?));
    (k.len() == 24).then_some((part(0)?, part(8)?, part(16)?))
}

/// Marque de la forme de la file dans `meta`.
const FORMAT_KEY: &[u8] = b"batches:format";
const FORMAT: u8 = 2;

/// Met la file à la forme courante, une fois par base. La version précédente
/// rangeait la file par (exécution, travail), sans compte, et ne comptait pas
/// les travaux par compte : chaque entrée est récrite sous son compte et
/// comptée. Les travaux eux-mêmes se lisent tels quels.
fn ensure_format(w: &WriteTx) -> Result<(), StoreError> {
    let mut buf = Vec::new();
    if w.get(TREE_META, FORMAT_KEY, &mut buf)? && buf == [FORMAT] {
        return Ok(());
    }
    let mut old: Vec<Vec<u8>> = Vec::new();
    w.scan(TREE_BATCHES_QUEUE, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
        if k.len() == 16 {
            old.push(k.to_vec());
        }
        Ok(true)
    })?;
    for k in old {
        w.del(TREE_BATCHES_QUEUE, &k)?;
        let id = u64::from_be_bytes(<[u8; 8]>::try_from(&k[8..]).unwrap_or_default());
        // Une entrée sans travail en attente lisible n'a plus lieu d'être.
        if let Some(job) = load(w, id)?.filter(|j| j.state == State::Pending) {
            w.put(TREE_BATCHES_QUEUE, &queue_key(job.user, job.run, job.id), &[])?;
            bump_user(w, job.user, 1)?;
        }
    }
    w.put(TREE_META, FORMAT_KEY, &[FORMAT])
}

/// Écrit un travail. `old` : son état précédent, `None` pour un nouveau.
/// Tient la file et les compteurs (par état, par compte) d'accord avec lui.
fn save(w: &WriteTx, old: Option<State>, new: &BatchJob) -> Result<(), StoreError> {
    if old != Some(new.state) {
        if let Some(old) = old {
            bump(w, old, -1)?;
        }
        bump(w, new.state, 1)?;
        let key = queue_key(new.user, new.run, new.id);
        if new.state == State::Pending {
            w.put(TREE_BATCHES_QUEUE, &key, &[])?;
            bump_user(w, new.user, 1)?;
        } else {
            w.del(TREE_BATCHES_QUEUE, &key)?;
            if old == Some(State::Pending) {
                bump_user(w, new.user, -1)?;
            }
        }
    }
    w.put(TREE_BATCHES, &new.id.to_be_bytes(), &new.encode())
}

/// Travaux en attente.
pub fn pending(r: &impl Reader) -> Result<u64, StoreError> {
    read_u64(r, counter(State::Pending))
}

/// La borne d'une instruction qui commence maintenant : le prochain
/// identifiant de sa table menante. `u64::MAX` pour une instruction qui lit
/// une ligne au plus (elle n'a pas de parcours).
pub fn lead_bound(r: &impl Reader, schema: &Schema, stmt: &CStmt) -> Result<u64, StoreError> {
    match lead_of(stmt) {
        Some((table, _)) => lingot_store::rows::peek_id(r, &schema.tables[table]),
        None => Ok(u64::MAX),
    }
}

/// (table, emplacement) de la table menante d'une instruction parcourue par
/// curseur.
fn lead_of(stmt: &CStmt) -> Option<(usize, usize)> {
    let (CStmt::InsertSelect { query, .. } | CStmt::Update { query, .. } | CStmt::Delete { query, .. }) = stmt else {
        return None;
    };
    query.page?;
    let lead = query.steps.get(query.lead())?;
    Some((lead.table, lead.slot))
}

/// Inscrit le travail de l'instruction `si` de `action`, dans la transaction
/// de l'action. `values` : paramètres et variables de l'action à cet endroit.
/// `user` : le compte auquel il est rattaché (`BatchJob::user`).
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
    ensure_format(w)?;
    // Une file ne grossit pas sans borne : au-delà, l'action échoue en
    // entier, et l'appelant réessaie plus tard. Un compte n'en prend qu'une
    // part : les autres gardent leurs places.
    let mine = match user {
        Some(u) => pending_of(w, u)?,
        None => 0,
    };
    let all = pending(w)?;
    let refused = mine >= BATCHES_PENDING_PER_USER
        || all >= BATCHES_PENDING_HARD_MAX
        || (all >= BATCHES_PENDING_MAX && !reserved(w, user, mine, run)?);
    if refused {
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
        bound: start.bound,
        walked: 0,
    };
    save(w, None, &job)?;
    Ok(id)
}

/// La file est pleine : cette exécution a-t-elle encore une place réservée ?
/// Oui si son compte n'avait aucun travail en attente avant elle (ses `mine`
/// travaux en attente sont tous ceux de l'exécution `run`) et qu'elle en a
/// inscrit moins de `BATCHES_RESERVED_PER_RUN`. Jamais sans compte : la part
/// réservée se mesure par compte.
fn reserved(w: &WriteTx, user: Option<u64>, mine: u64, run: Option<u64>) -> Result<bool, StoreError> {
    if user.is_none() || mine >= BATCHES_RESERVED_PER_RUN {
        return Ok(false);
    }
    let Some(run) = run else { return Ok(mine == 0) };
    // Les travaux de cette exécution : `mine` au plus sont lus.
    let mut of_run = 0u64;
    let (lo, hi) = (queue_key(user, run, 0), queue_key(user, run, u64::MAX));
    w.scan(
        TREE_BATCHES_QUEUE,
        Bound::Included(&lo),
        Bound::Included(&hi),
        &mut |_, _| {
            of_run += 1;
            Ok(true)
        },
    )?;
    Ok(of_run == mine)
}

/// Avancement d'un travail à son inscription.
#[derive(Clone, Debug, Default)]
pub struct Start {
    pub cursor: Vec<u8>,
    pub rows: u64,
    pub batches: u32,
    /// Borne du travail (`BatchJob::bound`) ; 0 pour une instruction inscrite
    /// entière derrière une autre : elle sera fixée quand son tour viendra.
    pub bound: u64,
}

/// Le premier lot d'une instruction `in batches`, dans la transaction de
/// l'action : rend (lignes écrites, curseur, fini). `bound` : la borne de
/// l'instruction, relevée juste avant.
pub(crate) fn first_batch(
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    stmt: &CStmt,
    bound: u64,
) -> Result<(u64, Vec<u8>, bool), ExecError> {
    run_batch(ex, s, stmt, &[], bound, Limits::default()).map(|(rows, cursor, finished, _)| (rows, cursor, finished))
}

pub fn load(r: &impl Reader, id: u64) -> Result<Option<BatchJob>, StoreError> {
    let mut buf = Vec::new();
    Ok(match r.get(TREE_BATCHES, &id.to_be_bytes(), &mut buf)? {
        true => BatchJob::decode(id, &buf),
        false => None,
    })
}

fn first_from(r: &impl Reader, lo: Bound<&[u8]>) -> Result<Option<(u64, u64, u64)>, StoreError> {
    let mut found = None;
    r.scan(TREE_BATCHES_QUEUE, lo, Bound::Unbounded, &mut |k, _| {
        found = queue_entry(k);
        // Une clé illisible est sautée.
        Ok(found.is_none())
    })?;
    Ok(found)
}

/// Où en est le tour de rôle : le dernier compte servi, et pour chaque
/// compte sa dernière exécution servie. Vit en mémoire : après un
/// redémarrage, le tour repart du début, sans rien perdre d'autre.
#[derive(Clone, Debug, Default)]
pub struct Turn {
    user: u64,
    runs: BTreeMap<u64, u64>,
}

/// Comptes dont le tour se souvient au plus : au-delà il oublie tout, et
/// chacun repart de sa première exécution.
const TURN_USERS_MAX: usize = 4096;

impl Turn {
    /// Note que l'exécution `run` du compte `user` (0 : sans compte) vient
    /// d'être servie.
    pub fn served(&mut self, user: u64, run: u64) {
        self.user = user;
        if self.runs.len() >= TURN_USERS_MAX && !self.runs.contains_key(&user) {
            self.runs.clear();
        }
        self.runs.insert(user, run);
    }
}

/// Le travail qui avance maintenant. Le tour passe au compte qui suit le
/// dernier servi (en revenant au premier après le dernier) ; dans ce compte,
/// à l'exécution qui suit sa dernière servie ; dans cette exécution, à son
/// premier travail. Mille exécutions d'un compte ne prennent donc qu'un tour
/// sur le nombre de comptes qui attendent. Les exécutions sans compte
/// (opérateur, planifiées, suites d'un effet lancé par l'une d'elles)
/// forment un groupe, servi comme un compte. Rend (compte, exécution,
/// travail).
pub fn next(r: &impl Reader, turn: &Turn) -> Result<Option<(u64, u64, u64)>, StoreError> {
    let after = queue_key(Some(turn.user), u64::MAX, u64::MAX);
    let first = match first_from(r, Bound::Excluded(&after))? {
        Some(found) => found,
        None => match first_from(r, Bound::Unbounded)? {
            Some(found) => found,
            None => return Ok(None),
        },
    };
    let Some(last) = turn.runs.get(&first.0) else {
        return Ok(Some(first));
    };
    let after = queue_key(Some(first.0), *last, u64::MAX);
    Ok(Some(match first_from(r, Bound::Excluded(&after))? {
        Some(found) if found.0 == first.0 => found,
        _ => first,
    }))
}

/// Clôt en échec le travail `job` et ceux qui le suivent dans son exécution :
/// les instructions d'une action s'exécutent dans l'ordre, ou pas du tout.
/// Rend le nombre de travaux clos.
fn fail_run(w: &WriteTx, job: &BatchJob, code: &str, now: i64) -> Result<u64, StoreError> {
    let mut ids = Vec::new();
    let (lo, hi) = (
        queue_key(job.user, job.run, job.id),
        queue_key(job.user, job.run, u64::MAX),
    );
    w.scan(
        TREE_BATCHES_QUEUE,
        Bound::Included(&lo),
        Bound::Included(&hi),
        &mut |k, _| {
            ids.extend(queue_entry(k).map(|e| e.2));
            Ok(true)
        },
    )?;
    let mut closed = 0;
    for id in ids {
        match if id == job.id { Some(job.clone()) } else { load(w, id)? } {
            Some(mut j) if j.state == State::Pending => {
                j.state = State::Failed;
                j.error = code.to_string();
                j.finished_at = now;
                save(w, Some(State::Pending), &j)?;
                closed += 1;
            }
            // Entrée sans travail en attente lisible : retirée de la file.
            _ => {
                w.del(TREE_BATCHES_QUEUE, &queue_key(job.user, job.run, id))?;
            }
        }
    }
    Ok(closed)
}

/// L'opérateur clôt le travail `id` et ceux qui le suivent dans son
/// exécution (`failed`, `CANCELLED`) ; les lots déjà validés restent. Rend le
/// nombre de travaux clos : 0 si le travail était déjà clos, `None` s'il
/// n'existe pas.
pub fn cancel(w: &WriteTx, id: u64, now: i64) -> Result<Option<u64>, StoreError> {
    ensure_format(w)?;
    Ok(match load(w, id)? {
        Some(job) if job.state == State::Pending => Some(fail_run(w, &job, CANCELLED, now)?),
        Some(_) => Some(0),
        None => None,
    })
}

/// L'opérateur clôt tous les travaux en attente du compte `user` (`None` :
/// ceux des exécutions sans compte). Rend le nombre de travaux clos.
pub fn cancel_user(w: &WriteTx, user: Option<u64>, now: i64) -> Result<u64, StoreError> {
    ensure_format(w)?;
    let mut ids = Vec::new();
    let (lo, hi) = (queue_key(user, 0, 0), queue_key(user, u64::MAX, u64::MAX));
    w.scan(
        TREE_BATCHES_QUEUE,
        Bound::Included(&lo),
        Bound::Included(&hi),
        &mut |k, _| {
            ids.extend(queue_entry(k).map(|e| e.2));
            Ok(true)
        },
    )?;
    let mut closed = 0;
    for id in ids {
        if let Some(mut j) = load(w, id)?.filter(|j| j.state == State::Pending) {
            j.state = State::Failed;
            j.error = CANCELLED.to_string();
            j.finished_at = now;
            save(w, Some(State::Pending), &j)?;
            closed += 1;
        }
    }
    Ok(closed)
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
        ExecError::Bound(c, _) => c,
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
            // Un texte ne devient pas un `json` : le type a changé.
            (Stored::Text(_), ColType::Json) => return None,
            (Stored::Text(s), _) => Value::text(s),
            (Stored::Date(d), _) => Value::Date(*d),
            (Stored::Ts(t), _) => Value::Ts(*t),
            (Stored::Enum(s), ColType::Enum(e)) => {
                Value::Enum(enums.get(e as usize)?.iter().position(|x| x == s)? as u8)
            }
            (Stored::Enum(_), _) => return None,
            (Stored::Dec(n, s), ColType::Decimal(d)) if *s == d => Value::Int(*n),
            (Stored::Dec(..), _) => return None,
            (Stored::Json(s), ColType::Json) => Value::text(s),
            (Stored::Json(_), _) => return None,
        };
    }
    Some(out)
}

/// L'instruction du travail dans le programme, si elle y est à l'identique
/// (même empreinte), avec les valeurs gardées remises à leur rang.
fn declared<'p>(program: &'p Program, job: &BatchJob) -> Option<(&'p Action, &'p CStmt, Vec<Value>)> {
    let a = program.actions.iter().find(|a| a.name == job.action)?;
    let stmt = a.stmts.get(job.stmt as usize)?;
    let batch = stmt.batch().filter(|b| b.print == job.print)?;
    let values = values_of(job, a, batch, &program.schema.enum_values())?;
    Some((a, stmt, values))
}

/// Travaux en attente que `program` clorait sans les exécuter : ceux dont
/// l'instruction n'y est plus à l'identique, et ceux qui les suivent dans
/// leur exécution. Sert à l'annoncer avant une migration ou au chargement
/// d'une source.
pub fn stale(r: &impl Reader, program: &Program) -> Result<u64, StoreError> {
    let mut keys: Vec<(u64, u64)> = Vec::new();
    r.scan(TREE_BATCHES_QUEUE, Bound::Unbounded, Bound::Unbounded, &mut |k, _| {
        // Les deux formes de la file rangent une exécution d'un seul tenant,
        // ses travaux dans l'ordre : (exécution, travail) finit la clé.
        let part = |back: usize| {
            let at = k.len().checked_sub(back)?;
            Some(u64::from_be_bytes(<[u8; 8]>::try_from(k.get(at..at + 8)?).ok()?))
        };
        if let (Some(run), Some(id)) = (part(16), part(8)) {
            keys.push((run, id));
        }
        Ok(true)
    })?;
    let (mut n, mut dead) = (0, None);
    for (run, id) in keys {
        if dead == Some(run) {
            n += 1;
        } else if let Some(job) = load(r, id)?.filter(|j| j.state == State::Pending)
            && declared(program, &job).is_none()
        {
            n += 1;
            dead = Some(run);
        }
    }
    Ok(n)
}

/// Un lot de l'instruction : rend (lignes écrites, nouveau curseur, fini,
/// lignes parcourues dans la table menante). Une ligne menante dont
/// l'identifiant atteint `bound` est lue, comptée, et écartée : elle est née
/// après le début de l'instruction.
fn run_batch(
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    stmt: &CStmt,
    cursor: &[u8],
    bound: u64,
    limits: Limits,
) -> Result<(u64, Vec<u8>, bool, u64), ExecError> {
    let (CStmt::InsertSelect { query, .. } | CStmt::Update { query, .. } | CStmt::Delete { query, .. }) = stmt else {
        return Ok((0, Vec::new(), true, 0));
    };
    // Une ligne au plus : l'instruction entière, sans curseur.
    let Some((_, lead)) = lead_of(stmt) else {
        return Ok((write_whole(ex, s, stmt)?.unwrap_or(0), Vec::new(), true, 1));
    };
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
                    if s.id(lead) >= bound {
                        return Ok(());
                    }
                    let mut row = Vec::with_capacity(query.project.len());
                    for e in &query.project {
                        row.push(ex.eval(e, s)?);
                    }
                    rows.push(row);
                    Ok(())
                })?;
                (
                    read,
                    crate::action::insert_rows(ex, s, *table, defaults, rows, *on_conflict_nothing, None)?,
                )
            }
            CStmt::Update { table, sets, .. } => {
                let slot = query.steps[0].slot;
                let mut ids = Vec::new();
                let read = ex.chunk(query, s, from, ask, &mut |_, s| {
                    if s.id(lead) < bound {
                        ids.push(s.id(slot));
                    }
                    Ok(())
                })?;
                (read, crate::action::update_ids(ex, s, *table, slot, sets, ids)?)
            }
            CStmt::Delete { table, .. } => {
                let slot = query.steps[0].slot;
                let mut ids = Vec::new();
                let read = ex.chunk(query, s, from, ask, &mut |_, s| {
                    if s.id(lead) < bound {
                        ids.push(s.id(slot));
                    }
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
    ensure_format(w)?;
    let Some(mut job) = load(w, id)?.filter(|j| j.state == State::Pending) else {
        return Ok(Progress::default());
    };
    let label = format!("action `{}`, `{}`", job.action, job.label);
    // Seul le premier travail de son exécution avance.
    let head = queue_key(job.user, job.run, 0);
    if first_from(w, Bound::Included(&head))? != Some((job.user.unwrap_or(0), job.run, id)) {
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
    let Some((action, stmt, values)) = declared(program, &job) else {
        return failed(w, &job, NO_LONGER_DECLARED);
    };
    // Son tour vient : l'instruction commence, sa borne est fixée. Elle voit
    // ce que les instructions d'avant, dans son exécution, ont écrit.
    if job.bound == 0 {
        job.bound = lead_bound(w, schema, stmt)?;
    }
    // Garde contre un travail sans fin. La borne écarte les lignes nées
    // après lui, mais une ligne d'avant peut repasser devant son curseur
    // chaque fois qu'une autre écriture la déplace dans l'index suivi (deux
    // `update` par lots qui modifient chacun la colonne que l'autre suit se
    // relancent ainsi sans fin). Un parcours honnête lit chaque ligne une
    // fois : au-delà de deux fois ce que la table a jamais compté, le
    // travail est clos.
    if let Some((table, _)) = lead_of(stmt) {
        let ever = lingot_store::rows::peek_id(w, &schema.tables[table])?.saturating_sub(1);
        if job.walked > ever.saturating_mul(2).saturating_add(BATCH_ROWS) {
            return failed(w, &job, RUNAWAY);
        }
    }
    let mark = w.mark();
    // `[server] max_rows_read` vaut pour ce lot.
    let spent = Cell::new(0u64);
    // Une exécution `operator` n'a pas d'utilisateur, même rattachée à un
    // compte (suite d'un effet) : `session.user_id` y vaut `null`.
    let session = if job.operator { None } else { job.user };
    let ex = Exec::new(schema, w, &values, session, job.now)
        .as_operator(job.operator)
        .sharing(&spent)
        .writing();
    let mut s = Slots::new(action.nslots);
    // La règle d'accès est rejugée à chaque lot, dans sa transaction, pour
    // le compte d'origine (rapport n° 35, M1) : un membre retiré pendant le
    // travail n'écrit ni ne lit plus rien. Échec : le travail est clos
    // `forbidden` sans écrire ce lot, et les suivants de l'exécution avec
    // lui. Une exécution `operator` (jeton, planification, suite d'effet)
    // n'a pas d'utilisateur à rejuger.
    if !job.operator {
        let judge = Exec::new(schema, w, &values, job.user, clock_now).sharing(&spent);
        match check_policy(&judge, &action.policy, &mut s) {
            Ok(()) => {}
            Err(ExecError::Store(e)) => return Err(ExecError::Store(e)),
            Err(_) => return failed(w, &job, FORBIDDEN),
        }
        s = Slots::new(action.nslots);
    }
    // L'historique des tables écrites par ce lot nomme l'action d'origine,
    // son utilisateur et son instant, comme pour le premier lot.
    w.set_author(Some(crate::action::author_of(session, &action.name, job.now)));
    let ran = run_batch(&ex, &mut s, stmt, &job.cursor, job.bound, limits);
    w.set_author(None);
    match ran {
        Ok((rows, cursor, finished, walked)) => {
            let changed = w.mark() != mark;
            job.rows += rows;
            job.batches += 1;
            job.walked += walked;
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
    /// Le tour après ces lots : la transaction suivante part de là.
    pub turn: Turn,
}

/// Exécute dans la transaction `w` un lot par tour, à partir de `turn` (voir
/// `next` : un compte après l'autre, puis une exécution après l'autre), tant
/// que le total tient dans `limits` : les bornes d'un lot valent pour la
/// transaction entière, donc une écriture ordinaire n'attend pas plus
/// qu'avant. Un travail compte pour une ligne au moins. Un travail qui échoue
/// ne défait que son propre lot ; les autres aboutissent.
pub fn run_group(
    w: &WriteTx,
    program: &Program,
    turn: Turn,
    limits: Limits,
    clock_now: i64,
) -> Result<Group, ExecError> {
    ensure_format(w)?;
    let started = Instant::now();
    let mut group = Group { done: Vec::new(), turn };
    let mut left = limits.rows.max(1);
    while let Some((user, run, id)) = next(w, &group.turn)? {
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
                    w.del(TREE_BATCHES_QUEUE, &queue_key(Some(user), run, id))?;
                }
                left = left.saturating_sub(p.walked.max(1));
                group.done.push((id, p));
                group.turn.served(user, run);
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

/// Ce que l'opérateur demande à voir de la liste des travaux.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub state: Option<State>,
    /// `Some(None)` : les travaux des exécutions sans compte.
    pub user: Option<Option<u64>>,
}

/// Travaux regardés au plus par une liste filtrée hors des travaux en
/// attente : les plus récents.
const LIST_SCAN_MAX: u64 = 100_000;

/// Les `n` travaux les plus récents que `filter` retient, le plus récent
/// d'abord. Les travaux en attente se lisent dans la file, donc tous, quel
/// que soit le nombre de travaux clos gardés ; les autres sont cherchés parmi
/// les `LIST_SCAN_MAX` derniers inscrits.
pub fn list(r: &impl Reader, filter: Filter, n: usize) -> Result<Vec<BatchJob>, StoreError> {
    if filter == Filter::default() {
        return recent(r, n as u64);
    }
    let keep = |j: &BatchJob| filter.state.is_none_or(|s| j.state == s) && filter.user.is_none_or(|u| j.user == u);
    let mut out = std::collections::VecDeque::new();
    if filter.state == Some(State::Pending) {
        let (lo, hi) = match filter.user {
            Some(u) => (queue_key(u, 0, 0), queue_key(u, u64::MAX, u64::MAX)),
            None => ([0u8; 24], [255u8; 24]),
        };
        let mut ids = Vec::new();
        r.scan(
            TREE_BATCHES_QUEUE,
            Bound::Included(&lo),
            Bound::Included(&hi),
            &mut |k, _| {
                ids.extend(queue_entry(k).map(|e| e.2));
                Ok(true)
            },
        )?;
        // Les plus récents : les plus grands identifiants.
        ids.sort_unstable_by(|a, b| b.cmp(a));
        for id in ids {
            if out.len() == n {
                break;
            }
            out.extend(load(r, id)?.filter(|j| keep(j)));
        }
        return Ok(out.into());
    }
    let from = read_u64(r, b"seq:batches")?.saturating_sub(LIST_SCAN_MAX);
    r.scan(
        TREE_BATCHES,
        Bound::Included(&from.to_be_bytes()),
        Bound::Unbounded,
        &mut |k, v| {
            if let Ok(id) = <[u8; 8]>::try_from(k)
                && let Some(job) = BatchJob::decode(u64::from_be_bytes(id), v)
                && keep(&job)
            {
                if out.len() == n {
                    out.pop_back();
                }
                out.push_front(job);
            }
            Ok(true)
        },
    )?;
    Ok(out.into())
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
            bound: 3001,
            walked: 4000,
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
    fn a_job_of_the_previous_version_is_still_read() {
        let j = BatchJob {
            id: 4,
            run: 4,
            action: "publish".into(),
            stmt: 1,
            label: "insert into feed".into(),
            print: 77,
            user: Some(3),
            operator: false,
            now: 12,
            names: vec!["post_id".into()],
            values: vec![Stored::Id(12)],
            state: State::Pending,
            cursor: vec![1, 2],
            rows: 1000,
            batches: 1,
            error: String::new(),
            finished_at: 0,
            bound: 0,
            walked: 0,
        };
        // La version 1 : les mêmes octets sans la borne ni le compte des
        // lignes parcourues (16 octets après `finished_at`).
        let mut v1 = j.encode();
        v1[0] = 1;
        let at = 3 + 8 + 4 + 16 + 8 + 8 + 8 + 4 + 8;
        v1.drain(at..at + 16);
        assert_eq!(BatchJob::decode(4, &v1), Some(j));
    }

    #[test]
    fn queue_keys_sort_by_account_then_run_then_job() {
        let mut keys = [
            queue_key(Some(2), 2, 5),
            queue_key(Some(2), 1, 9),
            queue_key(None, 7, 7),
            queue_key(Some(1), 8, 8),
            queue_key(Some(2), 2, 3),
        ];
        keys.sort();
        assert_eq!(
            keys,
            [
                queue_key(None, 7, 7),
                queue_key(Some(1), 8, 8),
                queue_key(Some(2), 1, 9),
                queue_key(Some(2), 2, 3),
                queue_key(Some(2), 2, 5),
            ]
        );
        assert_eq!(queue_entry(&queue_key(Some(2), 2, 5)), Some((2, 2, 5)));
        assert_eq!(queue_entry(&queue_key(None, 2, 5)), Some((0, 2, 5)));
        assert_eq!(queue_entry(&[0; 16]), None);
    }
}

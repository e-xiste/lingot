//! Interprétation des plans : expressions, jointures par boucles imbriquées,
//! agrégats, tri, limite, pagination par curseur.

use lingot_check::ir::*;
use lingot_store::schema::{IndexDef, TableDef};
use lingot_store::tz::{self, Tz};
use lingot_store::value::{
    DATE_MAX, DATE_MIN, TS_MAX, TS_MIN, civil_from_days, days_from_civil, pow10, round_div, write_text,
};
use lingot_store::{Reader, StoreError, encode_key_part, encode_text_prefix, prefix_end};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Bound;
use std::sync::Arc;

/// Échec d'une exécution, tel que le serveur le traduit en statut HTTP.
#[derive(Debug, Clone)]
pub enum ExecError {
    /// Session requise (redirection vers la page de connexion, ou 401).
    Unauthenticated,
    /// Règle d'accès refusée (403).
    Forbidden,
    /// Vue `returns one` sans ligne (404).
    NotFound,
    /// Curseur invalide (400).
    BadCursor,
    /// Action ou vue arrêtée avec ce code (400, ou le statut de son `check`).
    Failed(String),
    /// Une borne de taille a cédé (rapport n° 67, m3 et m4) : le code
    /// (`too_costly`, `overflow`) et la phrase qui nomme la borne, la clé à
    /// relever et la sortie. La phrase va au journal du serveur, et à la
    /// réponse en mode `dev` ; jamais à l'appelant d'une application servie.
    Bound(&'static str, String),
    Store(StoreError),
}

/// Deux échecs sont égaux quand ils s'arrêtent au même code : `Bound` est
/// `Failed` avec la phrase qui l'explique, et la phrase ne change pas ce que
/// l'appelant reçoit.
impl PartialEq for ExecError {
    fn eq(&self, other: &Self) -> bool {
        use ExecError::*;
        let code = |e: &ExecError| match e {
            Failed(c) => Some(c.clone()),
            Bound(c, _) => Some((*c).to_string()),
            _ => None,
        };
        match (self, other) {
            (Unauthenticated, Unauthenticated)
            | (Forbidden, Forbidden)
            | (NotFound, NotFound)
            | (BadCursor, BadCursor) => true,
            (Store(a), Store(b)) => a == b,
            (a, b) => code(a).is_some() && code(a) == code(b),
        }
    }
}

impl Eq for ExecError {}

impl From<StoreError> for ExecError {
    fn from(e: StoreError) -> Self {
        ExecError::Store(e)
    }
}

/// Une ligne liée à un emplacement, encodée telle que lue.
#[derive(Default, Clone)]
struct SlotRow {
    present: bool,
    table: usize,
    id: u64,
    buf: Vec<u8>,
    /// Lecture « index seul » : les colonnes relues de la clé d'index, à la
    /// place de `buf` (`decoded`). Aucune ligne n'est alors encodée pour
    /// être aussitôt décodée, colonne par colonne.
    vals: Vec<Value>,
    decoded: bool,
    /// Distance au centre d'un `within(...)`, en mètres (`distance`).
    dist: i64,
}

/// État d'une exécution : lignes liées, clé courante de la table menante,
/// groupe en cours de projection.
pub struct Slots {
    rows: Vec<SlotRow>,
    lead_key: Vec<u8>,
    gkeys: Vec<Value>,
    gaggs: Vec<Value>,
    /// Lignes que porte l'entrée liée en dernier : 1, sauf sous un index
    /// compté (issue #29), où une entrée vaut toutes les lignes de même
    /// clé. Seuls les agrégats le lisent.
    weight: u64,
}

impl Slots {
    pub fn new(n: usize) -> Slots {
        Slots {
            rows: (0..n).map(|_| SlotRow::default()).collect(),
            lead_key: Vec::new(),
            gkeys: Vec::new(),
            gaggs: Vec::new(),
            weight: 1,
        }
    }

    pub fn id(&self, slot: usize) -> u64 {
        self.rows[slot].id
    }

    /// Clé d'index de la dernière ligne lue dans la table menante d'une
    /// requête paginée : le curseur de la suite.
    pub fn lead_key(&self) -> &[u8] {
        &self.lead_key
    }

    /// Lie un emplacement à une ligne déjà lue.
    pub fn bind(&mut self, slot: usize, table: usize, id: u64, row: &[u8]) {
        let r = &mut self.rows[slot];
        r.present = true;
        r.table = table;
        r.id = id;
        r.decoded = false;
        r.buf.clear();
        r.buf.extend_from_slice(row);
    }
}

/// Résultat d'une requête.
#[derive(Debug, Default, PartialEq)]
pub struct Rows {
    pub rows: Vec<Vec<Value>>,
    /// Clé d'index de la dernière ligne, s'il en reste après elle.
    pub next_cursor: Option<Vec<u8>>,
    /// Clé d'index de la première ligne, s'il en reste avant elle (tranche
    /// 4) : le curseur de la page précédente, lu à rebours.
    pub prev_cursor: Option<Vec<u8>>,
}

type Leaf<'l, R> = dyn FnMut(&Exec<'_, R>, &mut Slots) -> Result<bool, ExecError> + 'l;

/// Page fusionnée : premier morceau lu dans chaque intervalle, et plus
/// grand morceau (issue #12). Petit d'abord : une page de 20 lignes tirées
/// de 5 000 comptes suivis ne lit guère plus de 5 000 entrées d'index.
const MERGE_FIRST_CHUNK: usize = 4;
const MERGE_MAX_CHUNK: usize = 256;

/// Un intervalle de page fusionnée : la ligne qui l'ouvre, ses bornes, sa
/// position (clé, exclue ?) et le morceau déjà lu.
struct MergeRun {
    row: SlotRow,
    /// Longueur du préfixe d'égalités : la fin de clé commence là.
    cut: usize,
    start: Vec<u8>,
    end: Option<Vec<u8>>,
    pos: Option<(Vec<u8>, bool)>,
    buf: std::collections::VecDeque<(Vec<u8>, Vec<u8>)>,
    done: bool,
    chunk: usize,
}

/// Fin de clé rangée pour le tas (le plus grand sort d'abord) : inversée à
/// l'endroit, telle quelle à rebours.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum MergeKey {
    Forward(std::cmp::Reverse<Vec<u8>>),
    Backward(Vec<u8>),
}

impl MergeKey {
    fn new(k: &[u8], back: bool) -> MergeKey {
        if back {
            MergeKey::Backward(k.to_vec())
        } else {
            MergeKey::Forward(std::cmp::Reverse(k.to_vec()))
        }
    }

    fn into_bytes(self) -> Vec<u8> {
        match self {
            MergeKey::Forward(std::cmp::Reverse(k)) | MergeKey::Backward(k) => k,
        }
    }
}

pub struct Exec<'a, R: Reader> {
    pub schema: &'a Schema,
    pub r: &'a R,
    pub params: &'a [Value],
    pub user: Option<u64>,
    /// L'appelant est l'opérateur (secret vérifié par le serveur) ou le
    /// planificateur : seule manière de passer une règle `operator`.
    operator: bool,
    /// Instant de l'exécution, en microsecondes : `now()` et `today()` sont
    /// stables pendant toute l'exécution.
    pub now: i64,
    /// Jour de `now` dans le fuseau de l'application, calculé une fois :
    /// `today()` est évalué par ligne et ne doit pas prendre de verrou.
    today: i32,
    /// Fuseau de l'application (`None` : UTC), pris une fois : `extract`,
    /// `date(...)` et `date ± interval` le lisent par ligne, sans verrou.
    tz: Option<Arc<Tz>>,
    /// Borne d'un texte calculé (rapport n° 67, m4) : 64 Kio, ou la limite
    /// de la colonne `text` pendant le calcul de la valeur qu'on y écrit
    /// (`eval_into`).
    text_cap: Cell<usize>,
    /// Lignes lues dans les tables.
    pub rows_read: Cell<u64>,
    /// Lignes que l'exécution peut lire : au-delà, elle échoue avec le code
    /// `too_costly`. L'opérateur n'a pas de budget.
    budget: u64,
    /// Octets de documents JSON parcourus par les lectures `json_*` et
    /// `json_each` de cette exécution.
    json_bytes: Cell<u64>,
    /// Octets JSON que l'exécution peut parcourir (`JSON_BYTES_BUDGET`) :
    /// au-delà, `too_costly`. L'opérateur n'a pas de budget.
    json_budget: u64,
    /// Compteur partagé avec les autres exécutions de la même requête HTTP
    /// (instructions d'une action, vues d'une page) : les budgets valent
    /// pour leur somme. Il porte les deux comptes : les lignes dans les
    /// 32 bits bas, les octets JSON dans les 32 bits hauts (voir
    /// `SHARED_ROWS`). Les appelants ne font que le créer à zéro.
    shared: Option<&'a Cell<u64>>,
    /// Parcours par morceaux (`chunk`) : lignes que la table menante peut
    /// encore rendre. `None` : sans limite.
    pace: Cell<Option<u64>>,
    /// Lectures `json_*` d'un document qui ne dépend d'aucune ligne (un
    /// paramètre, une variable, un littéral) : calculées une fois par
    /// exécution, rangées sous l'adresse de leur nœud. Les paramètres ne
    /// changent pas pendant une exécution (rapport n° 30, H1 : une
    /// projection sur `json_each` relisait `:doc` pour chaque élément).
    /// La clé est (lecture, document lu) : un `case` dont seules les
    /// conditions lisent une ligne garde une valeur par branche.
    json_memo: RefCell<Vec<((usize, usize), Value)>>,
    /// Motifs de `contains` et `starts_with` qui ne lisent aucune ligne
    /// (`row_free_text`), calculés une fois, rangés sous l'adresse de leur
    /// nœud (#27 : `lower(trim(:q))` coûtait trois allocations par ligne).
    pattern_memo: RefCell<Vec<(usize, Value)>>,
    /// Page précédente (tranche 4) : la table menante d'une vue paginée se
    /// lit à rebours, avant le curseur.
    backward: Cell<bool>,
    /// Page numérotée (issue #4) : lignes qui passent les conditions à
    /// sauter avant la page, lues mais ni projetées ni rendues.
    skip: Cell<u64>,
    /// Carburant qu'il reste à cette lecture pour ses appels d'extension
    /// par ligne (`[extensions] view_fuel`) ; `None` : aucun appel encore.
    ext_left: Cell<Option<u64>>,
    /// Budget de calcul de la requête qui porte l'exécution (issue #1) et
    /// temps de processeur du fil à sa prise, cherchés à la première
    /// lecture d'horloge. Épuisé, la lecture s'arrête avec `too_costly`.
    /// L'opérateur n'en a pas.
    cpu: CpuMeter,
}

/// Vrai si l'expression ne lit aucune ligne : sa valeur est la même pour
/// toute l'exécution.
fn row_free(e: &CExpr) -> bool {
    match e {
        CExpr::Const(_) | CExpr::Param(_) => true,
        CExpr::Json(_, a) => row_free(a),
        CExpr::Coalesce(a, b) => row_free(a) && row_free(b),
        CExpr::Case(whens, els) => whens.iter().all(|(c, v)| row_free(c) && row_free(v)) && row_free(els),
        _ => false,
    }
}

/// Un `case` dont chaque branche (pas forcément chaque condition) ne lit
/// aucune ligne : la lecture `json_*` de la branche retenue se calcule une
/// fois par branche (rapport n° 31, B1 : `json_int(case when e.index >= 0
/// then :doc end, '/n')` relisait le document pour chaque élément).
fn row_free_branches(e: &CExpr) -> bool {
    match e {
        CExpr::Case(whens, els) => whens.iter().all(|(_, v)| row_free(v)) && row_free(els),
        _ => false,
    }
}

thread_local! {
    /// Une lecture de ce fil a lu l'horloge (`now()`, `today()`) ou appelé
    /// une extension depuis `take_impure` : son résultat ne se réutilise pas
    /// (cache des résultats, #27).
    static IMPURE: Cell<bool> = const { Cell::new(false) };
}

fn mark_impure() {
    IMPURE.with(|c| c.set(true));
}

thread_local! {
    /// Une lecture de ce fil a lu l'appelant (`session.user_id`, une règle
    /// autre que `public`) depuis `take_caller_read` : son résultat ne vaut
    /// que pour cet appelant.
    static CALLER_READ: Cell<bool> = const { Cell::new(false) };
}

fn mark_caller_read() {
    CALLER_READ.with(|c| c.set(true));
}

/// Où une exécution trouve `session.visitor` (issue #5) : le serveur le
/// tient dans une variable de la tâche de la requête, que ce crate ne
/// connaît pas (comme le budget, `BUDGET_SOURCE`). Sans source : `null`.
static VISITOR_SOURCE: std::sync::OnceLock<fn() -> Option<std::sync::Arc<str>>> = std::sync::OnceLock::new();

/// Pose la source de `session.visitor` ; la première pose vaut.
pub fn set_visitor_source(f: fn() -> Option<std::sync::Arc<str>>) {
    let _ = VISITOR_SOURCE.set(f);
}

thread_local! {
    /// `session.visitor` posé sur ce fil par [`enter_visitor`] : il passe
    /// devant la source. Le fil d'écriture n'a pas la variable de tâche de
    /// la requête qu'il sert ; une page `cache` n'a pas de navigateur.
    static VISITOR_HERE: std::cell::RefCell<Option<Option<std::sync::Arc<str>>>> =
        const { std::cell::RefCell::new(None) };
}

/// Rend `session.visitor` à ce qu'il était quand le gardien tombe.
#[must_use]
pub struct VisitorGuard(Option<Option<std::sync::Arc<str>>>);

impl Drop for VisitorGuard {
    fn drop(&mut self) {
        let before = self.0.take();
        VISITOR_HERE.with(|v| *v.borrow_mut() = before);
    }
}

/// Pose `session.visitor` pour les calculs de ce fil jusqu'à la chute du
/// gardien, quelle que soit la source. À tenir autour d'un calcul
/// synchrone seulement : jamais à travers un `await`.
pub fn enter_visitor(visitor: Option<std::sync::Arc<str>>) -> VisitorGuard {
    VisitorGuard(VISITOR_HERE.with(|v| v.borrow_mut().replace(visitor)))
}

/// `session.visitor` tel qu'une exécution ouverte maintenant sur ce fil le
/// verrait.
pub fn current_visitor() -> Option<std::sync::Arc<str>> {
    VISITOR_HERE
        .with(|v| v.borrow().clone())
        .unwrap_or_else(|| VISITOR_SOURCE.get().and_then(|f| f()))
}

/// La valeur de `session.visitor` : elle lit l'appelant.
pub(crate) fn session_visitor() -> Value {
    mark_caller_read();
    current_visitor().as_deref().map_or(Value::Null, Value::text)
}

/// Vrai si une lecture de ce fil a lu l'appelant depuis l'appel précédent ;
/// remet le drapeau à faux.
pub fn take_caller_read() -> bool {
    CALLER_READ.with(|c| c.replace(false))
}

/// Vrai si une lecture de ce fil a lu l'horloge ou appelé une extension
/// depuis l'appel précédent ; remet le drapeau à faux.
pub fn take_impure() -> bool {
    IMPURE.with(|c| c.replace(false))
}

/// Vrai si l'expression ne lit aucune ligne, fonctions comprises
/// (`lower(trim(:q))`) : le motif d'un `contains` ou d'un `starts_with` se
/// calcule alors une fois par exécution, pas une fois par ligne (#27).
fn row_free_text(e: &CExpr) -> bool {
    match e {
        CExpr::Lower(a) | CExpr::Unary(_, a) => row_free_text(a),
        _ => row_free(e),
    }
}

/// Octets de documents JSON qu'une exécution peut parcourir (lectures
/// `json_*`, `json_each`), somme de toutes les exécutions d'une même requête
/// comme pour les lignes. Rapport n° 31, H1 : une lecture sur une ligne
/// relue (jointure, `exists` ou sous-requête corrélés) parcourt jusqu'à
/// 64 Kio à chaque passage ; 200 000 passages tenaient un fil 47 à 55 s.
/// 64 Mio : une page de 1 000 lignes (le plafond d'une vue) qui lit chacune
/// un document de taille maximale jusqu'à son dernier octet. Débit mesuré
/// du parcours en release : 450 Mo/s au pire (documents denses en
/// crochets et en clés), soit 0,15 s au plus.
pub const JSON_BYTES_BUDGET: u64 = 64 << 20;

/// Le compteur partagé d'une requête porte les lignes lues dans ses 32 bits
/// bas et les octets JSON parcourus dans ses 32 bits hauts. Les deux
/// budgets d'un appelant ordinaire tiennent dans leur moitié (au plus
/// 100 000 000 lignes, `JSON_BYTES_BUDGET` octets) ; l'opérateur, sans
/// budget, ne compte pas ses octets JSON.
const SHARED_ROWS: u64 = (1 << 32) - 1;
const SHARED_JSON_SHIFT: u32 = 32;

/// Rejoue sur le compteur partagé d'une requête (`Exec::sharing`) ce
/// qu'une lecture reprise du cache avait dépensé (`delta`, mêmes deux
/// moitiés), contre les mêmes budgets : `too_costly` si la somme les
/// dépasse, comme si la lecture avait été refaite (#27, rapport n° 77, M2).
/// L'opérateur n'a pas de budget.
pub fn replay_spent(spent: &Cell<u64>, delta: u64, operator: bool) -> Result<(), ExecError> {
    let v = spent.get().wrapping_add(delta);
    spent.set(v);
    if operator {
        return Ok(());
    }
    let rows = v & SHARED_ROWS;
    let json = v >> SHARED_JSON_SHIFT;
    if rows > ROW_BUDGET.load(std::sync::atomic::Ordering::Relaxed) || json > JSON_BYTES_BUDGET {
        return Err(ExecError::Failed("too_costly".into()));
    }
    Ok(())
}

/// Budget de lecture d'une exécution quand la configuration n'en dit rien.
pub const ROW_BUDGET_DEFAULT: u64 = 200_000;
static ROW_BUDGET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(ROW_BUDGET_DEFAULT);

/// Fixe le budget de lecture des exécutions à venir (`[server] max_rows_read`).
pub fn set_row_budget(rows: u64) {
    ROW_BUDGET.store(rows, std::sync::atomic::Ordering::Relaxed);
}

/// Budget de calcul d'une requête HTTP (issue #1, `[server] max_exec_ms`) :
/// du temps de processeur, pas du temps écoulé. Une machine chargée, ou un
/// attaquant qui la charge, n'use pas le budget des autres requêtes ; une
/// lecture coupée a coûté elle-même ce qu'elle a coûté (rapport n° 71, M2).
/// Les exécutions d'une même requête (vues d'une page, règles, action)
/// partagent `spent`.
/// `cancelled` : le client est parti (rapport n° 72, N1) ; la lecture
/// s'arrête au contrôle suivant, comme un budget épuisé.
#[derive(Clone, Debug)]
pub struct CpuBudget {
    pub limit_us: u64,
    pub spent: std::sync::Arc<std::sync::atomic::AtomicU64>,
    pub cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl CpuBudget {
    pub fn new(limit_us: u64) -> CpuBudget {
        CpuBudget {
            limit_us,
            spent: std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0)),
            cancelled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Le même budget, borné à `cap_us` de plus que ce qui est déjà
    /// dépensé : une action (fil d'écriture) a son propre plafond, plus
    /// court que celui de la requête (rapport n° 72, N4).
    pub fn capped(&self, cap_us: u64) -> CpuBudget {
        let spent = self.spent.load(std::sync::atomic::Ordering::Relaxed);
        CpuBudget {
            limit_us: self.limit_us.min(spent.saturating_add(cap_us)),
            spent: self.spent.clone(),
            cancelled: self.cancelled.clone(),
        }
    }

    /// Le code qui arrête l'exécution : `cancelled` si le client est parti
    /// (au journal, pas une faute de coût), `too_costly` si le budget est
    /// épuisé.
    fn exhausted(&self, used_us: u64) -> Option<&'static str> {
        use std::sync::atomic::Ordering::Relaxed;
        if self.cancelled.load(Relaxed) {
            Some("cancelled")
        } else if self.spent.load(Relaxed).saturating_add(used_us) > self.limit_us {
            Some("too_costly")
        } else {
            None
        }
    }
}

/// Temps de processeur du fil courant, en microsecondes. Hors de Linux,
/// le temps écoulé depuis le premier appel en tient lieu.
pub fn thread_cpu_us() -> u64 {
    #[cfg(target_os = "linux")]
    {
        let t = rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime);
        (t.tv_sec as u64).saturating_mul(1_000_000) + (t.tv_nsec as u64) / 1_000
    }
    #[cfg(not(target_os = "linux"))]
    {
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        T0.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64
    }
}

/// Où une exécution trouve le budget de la requête qui la porte : le
/// serveur le tient dans une variable de sa tâche, que ce crate ne connaît
/// pas. Sans source (import, lots de travail, essais), pas de budget.
static BUDGET_SOURCE: std::sync::OnceLock<fn() -> Option<CpuBudget>> = std::sync::OnceLock::new();

/// Pose la source des budgets ; la première pose vaut.
pub fn set_budget_source(f: fn() -> Option<CpuBudget>) {
    let _ = BUDGET_SOURCE.set(f);
}

thread_local! {
    /// Budget posé sur ce fil par `with_cpu_budget` : il passe devant la
    /// source. Le fil d'écriture et les fils bloquants n'ont pas la
    /// variable de tâche de la requête qu'ils servent.
    static BUDGET_HERE: RefCell<Option<Option<CpuBudget>>> = const { RefCell::new(None) };
}

/// Exécute `f` sous le budget `budget` (`None` : sans budget), sur ce fil,
/// quelle que soit la source.
pub fn with_cpu_budget<T>(budget: Option<CpuBudget>, f: impl FnOnce() -> T) -> T {
    let before = BUDGET_HERE.with(|d| d.replace(Some(budget)));
    let out = f();
    BUDGET_HERE.with(|d| *d.borrow_mut() = before);
    out
}

/// Le budget que verra une exécution ouverte maintenant sur ce fil.
pub fn current_cpu_budget() -> Option<CpuBudget> {
    BUDGET_HERE
        .with(|d| d.borrow().clone())
        .unwrap_or_else(|| BUDGET_SOURCE.get().and_then(|f| f()))
}

/// L'horloge du processeur est lue à la première ligne (le départ), puis
/// une ligne sur `BUDGET_EVERY` (environ 40 µs de parcours) ; une
/// exécution qui ne lit aucune ligne ne paie rien.
const BUDGET_EVERY: u64 = 1024;

/// Le budget d'une exécution et le temps de processeur du fil à sa prise.
/// À la fin de l'exécution, le temps pris est rendu au budget de la
/// requête : la suivante (autre vue de la page, action) part de ce qui
/// reste. Un champ sans durée de vie : sa fin n'allonge aucun emprunt.
struct CpuMeter(std::cell::OnceCell<Option<(CpuBudget, u64)>>);

impl Drop for CpuMeter {
    fn drop(&mut self) {
        if let Some(Some((b, t0))) = self.0.get() {
            let used = thread_cpu_us().saturating_sub(*t0);
            b.spent.fetch_add(used, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn truthy(v: &Value) -> bool {
    matches!(v, Value::Bool(true))
}

/// Aligne une valeur sur le type d'une colonne de clé (`id` et `int` se
/// confondent dans les littéraux).
fn coerce(v: Value, ty: ColType) -> Value {
    match (v, ty) {
        (Value::Int(n), ColType::Id) if n >= 0 => Value::Id(n as u64),
        (Value::Id(n), ColType::Int) if n <= i64::MAX as u64 => Value::Int(n as i64),
        (v, _) => v,
    }
}

fn compare(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Id(x), Value::Int(y)) | (Value::Int(y), Value::Id(x)) => {
            let ord = if *y < 0 { Ordering::Greater } else { x.cmp(&(*y as u64)) };
            Some(if matches!(a, Value::Id(_)) { ord } else { ord.reverse() })
        }
        _ => a.compare(b),
    }
}

/// Opérande d'une comparaison. Un nombre mis à l'échelle (`int` promu vers
/// un décimal, `round(x, s)` vers plus de décimales) se compare exactement,
/// sur 128 bits : une comparaison n'a pas de résultat qui déborde, et un
/// `int` trop grand pour l'échelle est plus grand (ou plus petit) que tout
/// décimal de 64 bits.
enum Operand {
    Value(Value),
    Wide(i128),
}

impl Operand {
    /// La valeur sur 64 bits, ou, hors des bornes, le côté où elle tombe :
    /// `Err(true)` au-dessus de tout `int`, `Err(false)` en dessous.
    fn narrow(self) -> Result<Value, bool> {
        match self {
            Operand::Value(v) => Ok(v),
            Operand::Wide(w) => i64::try_from(w).map(Value::Int).map_err(|_| w > 0),
        }
    }
}

fn compare_operands(a: &Operand, b: &Operand) -> Option<Ordering> {
    let wide = |o: &Operand| match o {
        Operand::Wide(w) => Some(*w),
        Operand::Value(Value::Int(n)) => Some(i128::from(*n)),
        Operand::Value(_) => None,
    };
    match (a, b) {
        (Operand::Value(x), Operand::Value(y)) => compare(x, y),
        _ => Some(wide(a)?.cmp(&wide(b)?)),
    }
}

/// Forme en octets d'une valeur, pour les clés de groupe.
fn group_bytes(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Null => out.push(0),
        Value::Id(n) => {
            out.push(1);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Int(n) | Value::Ts(n) => {
            out.push(2);
            out.extend_from_slice(&n.to_le_bytes());
        }
        Value::Bool(b) => out.extend_from_slice(&[3, *b as u8]),
        Value::Text(s) => {
            out.push(4);
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        Value::Date(d) => {
            out.push(5);
            out.extend_from_slice(&d.to_le_bytes());
        }
        Value::Enum(r) => out.extend_from_slice(&[6, *r]),
        // Ni une liste ni un fichier ne sont une clé de groupe.
        Value::List(_) | Value::File(_) => out.push(7),
    }
}

/// Débordement d'un calcul : l'exécution s'arrête avec ce code, comme un
/// `check` raté. Jamais de panique ni d'enroulement.
/// Rapport n° 84, M3 : plafond du texte où `contains`, `contains_all` et
/// `starts_with` cherchent (une concaténation de colonnes).
const HAYSTACK_MAX_BYTES: usize = 64 << 20;

fn overflow() -> ExecError {
    ExecError::Failed("overflow".into())
}

/// Date décalée de `days` jours (déjà signés), dans les bornes d'une date.
fn shift_date(day: i32, days: Option<i64>) -> Result<Value, ExecError> {
    days.and_then(|n| i64::from(day).checked_add(n))
        .filter(|d| (i64::from(DATE_MIN)..=i64::from(DATE_MAX)).contains(d))
        .map(|d| Value::Date(d as i32))
        .ok_or_else(overflow)
}

/// Division ou modulo par zéro : même voie que le débordement.
fn division_by_zero() -> ExecError {
    ExecError::Failed("division_by_zero".into())
}

/// Instant décalé, dans les bornes d'un instant (années 0 à 9999).
fn shift_ts(micros: Option<i64>) -> Result<Value, ExecError> {
    micros
        .filter(|t| (TS_MIN..=TS_MAX).contains(t))
        .map(Value::Ts)
        .ok_or_else(overflow)
}

/// Arithmétique : entiers vérifiés, dates en jours, durées en microsecondes
/// (des `Int`, comme les entiers). Un opérande nul donne nul. Les types sont
/// garantis par la compilation : un `Int` à côté d'un instant est une durée.
fn arith(op: ArithOp, x: Value, y: Value) -> Result<Value, ExecError> {
    Ok(match (op, x, y) {
        (_, Value::Int(a), Value::Int(b)) => Value::Int(
            match op {
                ArithOp::Add => a.checked_add(b),
                ArithOp::Sub => a.checked_sub(b),
                ArithOp::Mul => a.checked_mul(b),
                ArithOp::Div | ArithOp::Mod if b == 0 => return Err(division_by_zero()),
                // Comme PostgreSQL : le quotient tronque vers zéro, le reste
                // a le signe du dividende. `MIN / -1` déborde ; `MIN % -1`
                // vaut 0.
                ArithOp::Div => a.checked_div(b),
                ArithOp::Mod => Some(a.wrapping_rem(b)),
            }
            .ok_or_else(overflow)?,
        ),
        (ArithOp::Add, Value::Date(d), Value::Int(n)) | (ArithOp::Add, Value::Int(n), Value::Date(d)) => {
            shift_date(d, Some(n))?
        }
        (ArithOp::Sub, Value::Date(d), Value::Int(n)) => shift_date(d, n.checked_neg())?,
        (ArithOp::Sub, Value::Date(a), Value::Date(b)) => Value::Int(i64::from(a) - i64::from(b)),
        (ArithOp::Add, Value::Ts(t), Value::Int(n)) | (ArithOp::Add, Value::Int(n), Value::Ts(t)) => {
            shift_ts(t.checked_add(n))?
        }
        (ArithOp::Sub, Value::Ts(t), Value::Int(n)) => shift_ts(t.checked_sub(n))?,
        (ArithOp::Sub, Value::Ts(a), Value::Ts(b)) => Value::Int(a.checked_sub(b).ok_or_else(overflow)?),
        _ => Value::Null,
    })
}

/// Champ calendaire d'un jour (jours depuis l'époque).
fn day_part(part: Part, days: i64) -> i64 {
    match part {
        // 1970-01-01 est un jeudi (4) ; 0 = dimanche.
        Part::Dow => (days + 4).rem_euclid(7),
        _ => {
            let (y, m, d) = civil_from_days(days);
            match part {
                Part::Year => y,
                Part::Month => i64::from(m),
                _ => i64::from(d),
            }
        }
    }
}

/// `extract`, `date(...)` et le passage d'une date à un instant. Ni
/// allocation ni verrou : le fuseau est celui que l'exécution a pris.
fn unary(op: UnOp, v: Value, tz: Option<&Tz>) -> Result<Value, ExecError> {
    Ok(match (op, v) {
        // Heure locale naïve : minuit du jour, puis (après le décalage) retour
        // à l'instant. Les microsecondes passent telles quelles.
        (UnOp::DayLocal, Value::Date(d)) => Value::Ts(i64::from(d) * 86_400_000_000),
        (UnOp::FromLocal, Value::Ts(local)) => {
            let secs = tz::from_local(tz, local.div_euclid(1_000_000));
            shift_ts(
                secs.checked_mul(1_000_000)
                    .and_then(|t| t.checked_add(local.rem_euclid(1_000_000))),
            )?
        }
        (UnOp::DateOf, Value::Ts(t)) => Value::Date(tz::day_of(tz, t)),
        (UnOp::Extract(Part::Epoch), Value::Ts(t)) => Value::Int(t.div_euclid(1_000_000)),
        // Une durée : secondes entières, tronquées vers zéro.
        (UnOp::Extract(Part::Epoch), Value::Int(n)) => Value::Int(n / 1_000_000),
        (UnOp::Extract(part), Value::Ts(t)) => {
            let local = tz::local_secs(tz, t);
            let second = local.rem_euclid(86_400);
            Value::Int(match part {
                Part::Hour => second / 3600,
                Part::Minute => second % 3600 / 60,
                Part::Second => second % 60,
                _ => day_part(part, local.div_euclid(86_400)),
            })
        }
        (UnOp::Extract(part), Value::Date(d)) => Value::Int(day_part(part, i64::from(d))),
        // Premier jour de la semaine (lundi), du mois ou de l'année.
        (UnOp::Trunc(to), Value::Date(d)) => {
            let days = i64::from(d);
            let first = match to {
                // 1970-01-01 est un jeudi : lundi = 0 pour `(days + 3) % 7`.
                Trunc::Week => days - (days + 3).rem_euclid(7),
                Trunc::Month => {
                    let (y, m, _) = civil_from_days(days);
                    days_from_civil(y, m, 1)
                }
                Trunc::Year => days_from_civil(civil_from_days(days).0, 1, 1),
            };
            Value::Date(first as _)
        }
        // Décimaux : changement d'échelle, exact vers plus de décimales,
        // arrondi (moitié loin de zéro) vers moins.
        (UnOp::Scale(k), Value::Int(n)) => Value::Int(n.checked_mul(pow10(k)).ok_or_else(overflow)?),
        (UnOp::Round { drop, .. }, Value::Int(n)) => {
            Value::Int(round_div(i128::from(n), i128::from(pow10(drop))).ok_or_else(overflow)?)
        }
        _ => Value::Null,
    })
}

/// `round(a * b, s)` et `round(a / b, s)` : le produit ou le quotient exact
/// sur 128 bits, arrondi au plus proche, la moitié loin de zéro. Les
/// échelles viennent de la compilation. Un opérande nul donne nul.
fn round(op: RoundOp, x: Value, y: Value) -> Result<Value, ExecError> {
    let (Value::Int(a), Value::Int(b)) = (x, y) else {
        return Ok(Value::Null);
    };
    let (a, b) = (i128::from(a), i128::from(b));
    let (num, den) = match op {
        RoundOp::Mul { drop, .. } => (a * b, i128::from(pow10(drop))),
        RoundOp::Div { .. } if b == 0 => return Err(division_by_zero()),
        RoundOp::Div { shift, .. } if shift >= 0 => (a * i128::from(pow10(shift as u8)), b),
        RoundOp::Div { shift, .. } => (a, b * i128::from(pow10(shift.unsigned_abs()))),
    };
    round_div(num, den).map(Value::Int).ok_or_else(overflow)
}

/// Lecture `json_*` dans un document rangé (forme compacte). Ne fait jamais
/// échouer l'exécution : chemin absent, `null` JSON, autre type, nombre
/// hors des bornes ou trop fin donnent `null`.
///
/// Le document n'est pas analysé : la cible est trouvée dans le texte rangé
/// (déjà vérifié à l'entrée) en sautant ce qui la précède, sans allocation ;
/// seule une chaîne visée est décodée (rapport n° 29, M2). `json_get` rend
/// le texte de la cible tel quel : la sous-partie d'une forme compacte est
/// compacte. `at` est la cible trouvée par `json::at_text`.
fn json_read(read: &JsonRead, at: Option<&str>) -> Value {
    use lingot_syntax::json::{self, Json};
    let Some(at) = at else {
        return Value::Null;
    };
    let Some(&first) = at.as_bytes().first() else {
        return Value::Null;
    };
    let number = first == b'-' || first.is_ascii_digit();
    match (read.kind, first) {
        (_, b'n') => Value::Null,
        (JsonKind::Text, b'"') => match json::parse(at.as_bytes()) {
            Some(Json::Str(s)) => Value::text(&s),
            _ => Value::Null,
        },
        (JsonKind::Bool, b't') => Value::Bool(true),
        (JsonKind::Bool, b'f') => Value::Bool(false),
        // Un entier s'écrit sans point ni exposant : `1.0` et `1e2` n'en sont
        // pas. La forme JSON est déjà vérifiée à l'entrée.
        (JsonKind::Int, _) if number && !at.contains(['.', 'e', 'E']) => {
            at.parse::<i64>().map_or(Value::Null, Value::Int)
        }
        // Lu sur son texte, jamais par un flottant ; ni exposant, ni plus de
        // `s` décimales, ni arrondi.
        (JsonKind::Decimal(s), _) if number => {
            lingot_store::value::parse_decimal(at, s).map_or(Value::Null, Value::Int)
        }
        (JsonKind::Get, _) => Value::text(at),
        // Un identifiant : entier strictement positif, sans signe, point ni
        // exposant, dans la plage des clés (`u64`).
        (JsonKind::Id, b'1'..=b'9') if !at.contains(['.', 'e', 'E']) => {
            at.parse::<u64>().map_or(Value::Null, Value::Id)
        }
        _ => Value::Null,
    }
}

/// Texte calculé, dans la limite de taille : au-delà, même voie que le
/// débordement d'un calcul.
fn computed_text(s: String, cap: usize) -> Result<Value, ExecError> {
    if s.len() > cap {
        return Err(text_overflow(s.len(), cap));
    }
    Ok(Value::Text(s.into()))
}

/// Rapport n° 67 (m4) : un texte calculé a passé sa borne. Avant, `overflow`
/// sans un mot ; la phrase nomme la borne et les sorties.
fn text_overflow(got: usize, cap: usize) -> ExecError {
    let why = format!(
        "lingot: overflow: a computed text (`||`, `trim`, `upper`, `lpad`) of {got} bytes or more exceeds {cap} bytes: in a view, a computed text is bounded by {TEXT_MAX_BYTES} bytes; in an action, by the largest `max_bytes` of a `text` column of the application, never less than {TEXT_MAX_BYTES} bytes: raise `max_bytes` on the column the text is meant for, write the parameter as is, or compute in an extension function"
    );
    eprintln!("{why}");
    ExecError::Bound("overflow", why)
}

/// `lpad` : complète à gauche jusqu'à `width` caractères. Un texte déjà assez
/// long est rendu tel quel, jamais tronqué (écart assumé avec PostgreSQL).
fn lpad(t: Box<str>, width: u8, pad: char, cap: usize) -> Result<Value, ExecError> {
    if t.len() > cap {
        return Err(text_overflow(t.len(), cap));
    }
    // Au plus `width` caractères sont comptés.
    let have = t.chars().take(usize::from(width)).count();
    let missing = usize::from(width) - have;
    if missing == 0 {
        return Ok(Value::Text(t));
    }
    let mut out = String::with_capacity(t.len() + missing * pad.len_utf8());
    out.extend(std::iter::repeat_n(pad, missing));
    out.push_str(&t);
    computed_text(out, cap)
}

enum Acc {
    Count(u64),
    /// Somme sur 128 bits : seul le total final est jugé, pour qu'il ne
    /// dépende pas de l'ordre de lecture (donc de l'index choisi). 2^64 lignes
    /// de 64 bits tiennent dans 128 bits : l'addition ne déborde jamais.
    Sum(Option<i128>),
    Best(Value),
}

fn sort_rows(rows: &mut [(Vec<Value>, Vec<Value>)], sort: &[SortKey]) {
    rows.sort_by(|a, b| {
        for (i, k) in sort.iter().enumerate() {
            let ord = match (a.0[i].is_null(), b.0[i].is_null()) {
                (true, true) => Ordering::Equal,
                (true, false) => {
                    if k.nulls_first {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    }
                }
                (false, true) => {
                    if k.nulls_first {
                        Ordering::Greater
                    } else {
                        Ordering::Less
                    }
                }
                (false, false) => {
                    let o = compare(&a.0[i], &b.0[i]).unwrap_or(Ordering::Equal);
                    if k.desc { o.reverse() } else { o }
                }
            };
            if ord != Ordering::Equal {
                return ord;
            }
        }
        Ordering::Equal
    });
}

impl<'a, R: Reader> Exec<'a, R> {
    /// La valeur écrite dans la colonne `col` de `table` (rapport n° 67,
    /// m4) : un texte calculé y suit la limite de la colonne, jamais moins
    /// que 64 Kio. La mémoire reste bornée : chaque nœud de l'expression
    /// tient au plus cette limite (16 Mio au plafond), la profondeur est
    /// celle de la source, et une seule écriture s'exécute à la fois.
    pub fn eval_into(&self, table: usize, col: usize, e: &CExpr, s: &mut Slots) -> Result<Value, ExecError> {
        let c = &self.schema.tables[table].cols[col];
        if c.ty != ColType::Text || matches!(e, CExpr::Param(_) | CExpr::Const(_)) {
            return self.eval(e, s);
        }
        let before = self.text_cap.replace(c.text_limit().max(self.text_cap.get()));
        let v = self.eval(e, s);
        self.text_cap.set(before);
        v
    }

    pub fn new(schema: &'a Schema, r: &'a R, params: &'a [Value], user: Option<u64>, now: i64) -> Self {
        // Le seul verrou de l'exécution sur le fuseau.
        let tz = tz::current();
        Exec {
            schema,
            r,
            params,
            user,
            operator: false,
            now,
            today: tz::day_of(tz.as_deref(), now),
            tz,
            text_cap: Cell::new(TEXT_MAX_BYTES),
            rows_read: Cell::new(0),
            budget: ROW_BUDGET.load(std::sync::atomic::Ordering::Relaxed),
            json_bytes: Cell::new(0),
            json_budget: JSON_BYTES_BUDGET,
            shared: None,
            pace: Cell::new(None),
            json_memo: RefCell::new(Vec::new()),
            pattern_memo: RefCell::new(Vec::new()),
            backward: Cell::new(false),
            skip: Cell::new(0),
            ext_left: Cell::new(None),
            cpu: CpuMeter(std::cell::OnceCell::new()),
        }
    }

    /// La table menante peut-elle rendre une ligne de plus ? La compte.
    fn admit(&self) -> bool {
        match self.pace.get() {
            None => true,
            Some(0) => false,
            Some(n) => {
                self.pace.set(Some(n - 1));
                true
            }
        }
    }

    /// Compte les lectures dans `spent`, commun à plusieurs exécutions.
    pub fn sharing(mut self, spent: &'a Cell<u64>) -> Self {
        self.shared = Some(spent);
        self
    }

    /// Fixe le budget de lecture de cette exécution.
    pub fn with_budget(mut self, rows: u64) -> Self {
        self.budget = rows;
        self
    }

    /// Marque l'exécution comme venant de l'opérateur.
    /// Instruction d'une action (agent neuf de Notes, 26 décembre 2026) : un
    /// texte calculé y est borné par la plus grande limite de colonne `text`
    /// que l'application déclare (`max_bytes`), jamais moins que 64 Kio, et
    /// non plus seulement quand il est la valeur écrite. `check
    /// length(trim(:body)) <= 20000` ou `where body <> trim(:body)` passent
    /// sur un texte que la colonne admet. La mémoire reste bornée comme pour
    /// `eval_into` : une seule écriture s'exécute à la fois. Une vue garde
    /// 64 Kio : les lectures sont concurrentes.
    pub fn writing(self) -> Self {
        let widest = self
            .schema
            .tables
            .iter()
            .flat_map(|t| t.cols.iter())
            .filter(|c| c.ty == ColType::Text)
            .map(|c| c.text_limit())
            .max()
            .unwrap_or(0);
        self.text_cap.set(widest.max(TEXT_MAX_BYTES));
        self
    }

    pub fn as_operator(mut self, operator: bool) -> Self {
        self.operator = operator;
        if operator {
            self.budget = u64::MAX;
            self.json_budget = u64::MAX;
            let _ = self.cpu.0.set(None);
        }
        self
    }

    /// Les paramètres viennent d'un tiers (la suite `then` ou `else` d'un
    /// effet reçoit la réponse d'un partenaire) : le budget d'octets JSON
    /// vaut même pour l'opérateur. Le secret vérifié n'est pas l'auteur du
    /// document (rapport n° 33, M2).
    pub fn foreign_json(mut self, foreign: bool) -> Self {
        if foreign {
            self.json_budget = JSON_BYTES_BUDGET;
        }
        self
    }

    /// Compte une ligne lue. Le budget borne le coût d'une exécution quelle
    /// que soit la requête : une jointure peu sélective, un parcours déclaré
    /// filtré, un agrégat sur une grande plage s'arrêtent ici au lieu de
    /// tenir un cœur.
    pub(crate) fn read_one(&self) -> Result<(), ExecError> {
        let mut n = self.rows_read.get() + 1;
        self.rows_read.set(n);
        // Le temps, en plus du nombre : un budget de lignes relevé pour une
        // grande table (`max_rows_read`) ne borne plus la durée.
        // Départ à la première ligne (rapport n° 72, N3) : le contrôle de la
        // ligne `BUDGET_EVERY` compte déjà tout ce qui précède.
        let meter = self
            .cpu
            .0
            .get_or_init(|| current_cpu_budget().map(|b| (b, thread_cpu_us())));
        if n.is_multiple_of(BUDGET_EVERY)
            && let Some((b, t0)) = meter
            && let Some(code) = b.exhausted(thread_cpu_us().saturating_sub(*t0))
        {
            return Err(ExecError::Failed(code.into()));
        }
        if let Some(spent) = self.shared {
            let v = spent.get().wrapping_add(1);
            spent.set(v);
            n = v & SHARED_ROWS;
        }
        if n > self.budget {
            return Err(ExecError::Failed("too_costly".into()));
        }
        Ok(())
    }

    /// Compte des octets JSON parcourus. `json_each` compte avant
    /// d'analyser ; une lecture `json_*`, après avoir trouvé sa cible (son
    /// coût est borné par un document) et avant de la décoder.
    fn json_spend(&self, bytes: usize) -> Result<(), ExecError> {
        if self.json_budget == u64::MAX {
            return Ok(());
        }
        let bytes = bytes as u64;
        let mut n = self.json_bytes.get() + bytes;
        self.json_bytes.set(n);
        if let Some(spent) = self.shared {
            let v = spent.get().saturating_add(bytes << SHARED_JSON_SHIFT);
            spent.set(v);
            n = v >> SHARED_JSON_SHIFT;
        }
        if n > self.json_budget {
            return Err(ExecError::Failed("too_costly".into()));
        }
        Ok(())
    }

    /// `contains(a, b)`, `starts_with(a, b)` : `test(texte, motif)`, `null`
    /// si l'un des deux l'est. Le motif qui ne lit aucune ligne se calcule
    /// une fois par exécution et se prête sans copie ; une colonne se lit
    /// dans la ligne, sans copie (#27 : le compte d'une recherche lit un
    /// million de lignes).
    /// Rapport n° 84, M3 : le texte où l'on cherche n'est que lu ; un
    /// `title || ' ' || body` y prend la place de ses parties, déjà bornées
    /// par leurs colonnes, sans la borne des textes calculés.
    fn haystack(&self, a: &CExpr, s: &mut Slots) -> Result<Value, ExecError> {
        let before = self.text_cap.replace(self.text_cap.get().max(HAYSTACK_MAX_BYTES));
        let v = self.eval(a, s);
        self.text_cap.set(before);
        v
    }

    fn text_test(&self, a: &CExpr, b: &CExpr, s: &mut Slots, test: fn(&str, &str) -> bool) -> Result<Value, ExecError> {
        if !row_free_text(b) {
            return Ok(match (self.haystack(a, s)?, self.eval(b, s)?) {
                (Value::Text(t), Value::Text(p)) => Value::Bool(test(&t, &p)),
                _ => Value::Null,
            });
        }
        let key = b as *const CExpr as usize;
        let known = self.pattern_memo.borrow().iter().any(|(k, _)| *k == key);
        if !known {
            let v = self.eval(b, s)?;
            self.pattern_memo.borrow_mut().push((key, v));
        }
        if let CExpr::Col { slot, col } = a {
            let r = &s.rows[*slot];
            if r.present && !r.decoded {
                let memo = self.pattern_memo.borrow();
                let p = memo.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
                return Ok(match (self.schema.tables[r.table].layout.text(&r.buf, *col), p) {
                    (Some(t), Some(Value::Text(p))) => Value::Bool(test(t, p)),
                    _ => Value::Null,
                });
            }
        }
        // Le texte d'abord (il peut lui-même calculer un motif), puis le
        // motif prêté.
        let t = self.haystack(a, s)?;
        let memo = self.pattern_memo.borrow();
        Ok(match (t, memo.iter().find(|(k, _)| *k == key).map(|(_, v)| v)) {
            (Value::Text(t), Some(Value::Text(p))) => Value::Bool(test(&t, p)),
            _ => Value::Null,
        })
    }

    /// Lecture `json_*` (nœud `e`) d'un document qui ne dépend d'aucune
    /// ligne (`doc`) : calculée une fois par exécution.
    fn json_once(&self, e: &CExpr, read: &JsonRead, doc: &CExpr, s: &mut Slots) -> Result<Value, ExecError> {
        let key = (e as *const CExpr as usize, doc as *const CExpr as usize);
        if let Some((_, v)) = self.json_memo.borrow().iter().find(|(k, _)| *k == key) {
            return Ok(v.clone());
        }
        let v = match self.eval(doc, s)? {
            Value::Text(text) => self.json_at(read, &text)?,
            _ => Value::Null,
        };
        self.json_memo.borrow_mut().push((key, v.clone()));
        Ok(v)
    }

    /// Une lecture `json_*`, comptée dans le budget d'octets JSON : le
    /// texte parcouru va jusqu'à la fin de la cible ; une cible absente
    /// compte le document entier (borne haute du parcours).
    fn json_at(&self, read: &JsonRead, doc: &str) -> Result<Value, ExecError> {
        let at = lingot_syntax::json::at_text(doc, &read.tokens);
        let reach = at.map_or(doc.len(), |t| t.as_ptr() as usize - doc.as_ptr() as usize + t.len());
        self.json_spend(reach)?;
        Ok(json_read(read, at))
    }

    /// Évalue une expression. Logique à trois valeurs : `Null` est l'inconnu.
    pub fn eval(&self, e: &CExpr, s: &mut Slots) -> Result<Value, ExecError> {
        Ok(match e {
            CExpr::Const(v) => v.clone(),
            CExpr::Param(i) => self.params[*i].clone(),
            CExpr::SessionUser => {
                mark_caller_read();
                self.user.map_or(Value::Null, Value::Id)
            }
            CExpr::SessionVisitor => session_visitor(),
            CExpr::Col { slot, col } => {
                let r = &s.rows[*slot];
                if !r.present {
                    Value::Null
                } else if r.decoded {
                    r.vals[*col].clone()
                } else {
                    self.schema.tables[r.table].layout.get(&r.buf, r.id, *col)
                }
            }
            // À la seconde : un instant écrit se relit tel qu'il est rendu.
            CExpr::Now => {
                mark_impure();
                Value::Ts(self.now.div_euclid(1_000_000) * 1_000_000)
            }
            CExpr::Today => {
                mark_impure();
                Value::Date(self.today)
            }
            CExpr::Lower(a) => match self.eval(a, s)? {
                Value::Text(t) => Value::Text(t.to_lowercase().into()),
                _ => Value::Null,
            },
            // La valeur courante d'une suite tient dans l'identifiant de son
            // emplacement.
            CExpr::SeriesValue(slot) => Value::Int(s.rows[*slot].id as i64),
            // L'élément courant d'un `json_each` : sa forme compacte dans le
            // tampon de l'emplacement, son rang dans l'identifiant.
            CExpr::EachValue(slot) => match std::str::from_utf8(&s.rows[*slot].buf) {
                Ok(t) => Value::text(t),
                Err(_) => Value::Null,
            },
            CExpr::EachIndex(slot) => Value::Int(s.rows[*slot].id as i64),
            // Des mètres : un `decimal(3)` en kilomètres.
            CExpr::Distance(slot) => Value::Int(s.rows[*slot].dist),
            // Sous-chaîne exacte, octet pour octet : aucun caractère n'est
            // spécial, un motif vide est toujours présent.
            CExpr::Contains(a, b) => self.text_test(a, b, s, |t, p| t.contains(p))?,
            CExpr::ContainsAll(a, b) => {
                // Issue #11 : seize mots au plus, comme `matches`.
                if row_free_text(b)
                    && let Value::Text(p) = self.eval(b, s)?
                    && p.split_whitespace().nth(CONTAINS_ALL_MAX_WORDS).is_some()
                {
                    return Err(ExecError::Bound(
                        "too_costly",
                        format!(
                            "`contains_all` received more than {CONTAINS_ALL_MAX_WORDS} words: ask for fewer words"
                        ),
                    ));
                }
                self.text_test(a, b, s, |t, p| p.split_whitespace().all(|w| t.contains(w)))?
            }
            // Sensible à la casse, comme `=` ; un préfixe vide commence tout
            // texte.
            CExpr::StartsWith(a, b) => self.text_test(a, b, s, |t, p| t.starts_with(p))?,
            CExpr::Only(a, b) => match (self.eval(a, s)?, self.eval(b, s)?) {
                (Value::Text(t), Value::Text(set)) => Value::Bool(t.chars().all(|c| set.contains(c))),
                _ => Value::Null,
            },
            CExpr::Length(a) => match self.eval(a, s)? {
                Value::Text(t) => Value::Int(t.chars().count() as i64),
                _ => Value::Null,
            },
            CExpr::Coalesce(a, b) => match self.eval(a, s)? {
                Value::Null => self.eval(b, s)?,
                v => v,
            },
            // Paresseux : seule la branche retenue est évaluée, et aucune
            // condition après elle.
            CExpr::Case(whens, els) => {
                for (cond, value) in whens {
                    if truthy(&self.eval(cond, s)?) {
                        return self.eval(value, s);
                    }
                }
                self.eval(els, s)?
            }
            CExpr::Arith(op, a, b) => {
                let (x, y) = (self.eval(a, s)?, self.eval(b, s)?);
                arith(*op, x, y)?
            }
            CExpr::Round(op, a, b) => {
                let (x, y) = (self.eval(a, s)?, self.eval(b, s)?);
                round(*op, x, y)?
            }
            CExpr::Interval(micros) => Value::Int(*micros),
            CExpr::Decimal(n, _) => Value::Int(*n),
            CExpr::Json(read, a) if row_free(a) => self.json_once(e, read, a, s)?,
            CExpr::Json(read, a) if row_free_branches(a) => {
                let CExpr::Case(whens, els) = &**a else {
                    unreachable!("row_free_branches ne vaut que pour un case");
                };
                // Mêmes règles que `case` : la première condition vraie.
                let mut doc: &CExpr = els;
                for (cond, value) in whens {
                    if truthy(&self.eval(cond, s)?) {
                        doc = value;
                        break;
                    }
                }
                self.json_once(e, read, doc, s)?
            }
            CExpr::Json(read, a) => match self.eval(a, s)? {
                Value::Text(doc) => self.json_at(read, &doc)?,
                _ => Value::Null,
            },
            CExpr::Unary(op, a) => match (op, self.eval(a, s)?) {
                (_, Value::Null) => Value::Null,
                (UnOp::Upper, Value::Text(t)) => computed_text(t.to_uppercase(), self.text_cap.get())?,
                (UnOp::Unaccent, Value::Text(t)) => {
                    // Une clé : coupée à la borne, jamais `overflow`
                    // (rapport n° 70, A-m6).
                    Value::Text(lingot_store::search::unaccent_within(&t, self.text_cap.get()).into())
                }
                (UnOp::Trim, Value::Text(t)) => {
                    let cut = t.trim();
                    if cut.len() > self.text_cap.get() {
                        return Err(text_overflow(cut.len(), self.text_cap.get()));
                    }
                    // Rien à retirer : le texte est rendu sans copie.
                    if cut.len() == t.len() {
                        Value::Text(t)
                    } else {
                        Value::text(cut)
                    }
                }
                (UnOp::TrimAscii, Value::Text(t)) => {
                    let cut = t.trim_ascii();
                    if cut.len() == t.len() {
                        Value::Text(t)
                    } else {
                        Value::text(cut)
                    }
                }
                (UnOp::StripAlnum, Value::Text(t)) => {
                    Value::text(&t.chars().filter(|c| !c.is_alphanumeric()).collect::<String>())
                }
                (UnOp::Lpad(width, pad), Value::Text(t)) => lpad(t, *width, *pad, self.text_cap.get())?,
                // Lus dans la référence : le contenu n'est jamais chargé.
                (UnOp::FileName, Value::File(f)) => Value::Text(f.name),
                (UnOp::FileSize, Value::File(f)) => Value::Int(f.size as i64),
                (UnOp::WordCount, Value::Text(t)) => Value::Int(t.split_whitespace().count() as i64),
                (UnOp::FileType, Value::File(f)) => f.kind.name().map_or(Value::Null, Value::text),
                (UnOp::ToText(ty), v) => {
                    let mut out = String::new();
                    self.write_text(&v, *ty, &mut out);
                    Value::Text(out.into())
                }
                (op, v) => unary(*op, v, self.tz.as_deref())?,
            },
            CExpr::Text(f, args) => {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval(a, s)?);
                }
                text_fn(*f, &vals)
            }
            CExpr::Concat(parts) => {
                // Toutes les parties sont évaluées, même après un nul : une
                // erreur de calcul ne dépend pas de l'ordre des opérandes.
                let mut out = String::new();
                let mut null = false;
                for p in parts {
                    // La conversion écrit droit dans le résultat.
                    let (v, ty) = match p {
                        CExpr::Unary(UnOp::ToText(ty), inner) => (self.eval(inner, s)?, *ty),
                        _ => (self.eval(p, s)?, ColType::Text),
                    };
                    if v.is_null() {
                        null = true;
                    } else if !null {
                        self.write_text(&v, ty, &mut out);
                        if out.len() > self.text_cap.get() {
                            return Err(text_overflow(out.len(), self.text_cap.get()));
                        }
                    }
                }
                if null { Value::Null } else { Value::Text(out.into()) }
            }
            CExpr::Not(a) => match self.eval(a, s)? {
                Value::Bool(b) => Value::Bool(!b),
                _ => Value::Null,
            },
            CExpr::And(list) => {
                let mut unknown = false;
                for x in list {
                    match self.eval(x, s)? {
                        Value::Bool(false) => return Ok(Value::Bool(false)),
                        Value::Bool(true) => {}
                        _ => unknown = true,
                    }
                }
                if unknown { Value::Null } else { Value::Bool(true) }
            }
            CExpr::Or(list) => {
                let mut unknown = false;
                for x in list {
                    match self.eval(x, s)? {
                        Value::Bool(true) => return Ok(Value::Bool(true)),
                        Value::Bool(false) => {}
                        _ => unknown = true,
                    }
                }
                if unknown { Value::Null } else { Value::Bool(false) }
            }
            CExpr::Cmp(op, a, b) => {
                let (x, y) = (self.operand(a, s)?, self.operand(b, s)?);
                match compare_operands(&x, &y) {
                    None => Value::Null,
                    Some(o) => Value::Bool(match op {
                        CmpOp::Eq => o == Ordering::Equal,
                        CmpOp::Ne => o != Ordering::Equal,
                        CmpOp::Lt => o == Ordering::Less,
                        CmpOp::Le => o != Ordering::Greater,
                        CmpOp::Gt => o == Ordering::Greater,
                        CmpOp::Ge => o != Ordering::Less,
                    }),
                }
            }
            CExpr::IsNull(a, negated) => Value::Bool(self.eval(a, s)?.is_null() != *negated),
            CExpr::InList(a, vals) => match self.operand(a, s)? {
                Operand::Value(Value::Null) => Value::Null,
                v => Value::Bool(
                    vals.iter()
                        .any(|x| compare_operands(&v, &Operand::Value(x.clone())) == Some(Ordering::Equal)),
                ),
            },
            CExpr::Exists { query, negated } => Value::Bool(self.exists(query, s)? != *negated),
            CExpr::Array(query) => Value::List(self.query(query, s, None)?.rows),
            CExpr::Scalar(query) => self
                .query(query, s, None)?
                .rows
                .into_iter()
                .next()
                .and_then(|r| r.into_iter().next())
                .unwrap_or(Value::Null),
            CExpr::Agg(i) => s.gaggs[*i].clone(),
            CExpr::GroupKey(i) => s.gkeys[*i].clone(),
            // Un appel par ligne n'est jamais évalué en lisant la ligne :
            // `lingot check` ne l'admet que comme colonne entière de la
            // projection d'une vue, que `query` appelle après `limit`.
            // Ailleurs, seule la condition entière d'un `check` de vue
            // l'appelle (26 décembre 2026) : une fois par lecture.
            CExpr::Ext(f, args) => {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.eval(a, s)?);
                }
                mark_impure();
                crate::ext::view_call(f, &vals, &self.ext_left)?
            }
        })
    }

    /// Projette la ligne courante. Une colonne calculée par une fonction
    /// d'extension reste `null` pour l'instant : ses arguments sont évalués
    /// ici et rangés à la suite de `keys` (après les clés de tri), l'appel
    /// se fait dans `ext_columns`, sur les seules lignes rendues.
    fn project(&self, q: &Query, s: &mut Slots, keys: &mut Vec<Value>) -> Result<Vec<Value>, ExecError> {
        let mut row = Vec::with_capacity(q.project.len());
        for e in &q.project {
            match e {
                CExpr::Ext(_, args) => {
                    for a in args {
                        keys.push(self.eval(a, s)?);
                    }
                    row.push(Value::Null);
                }
                e => row.push(self.eval(e, s)?),
            }
        }
        Ok(row)
    }

    /// Les appels par ligne d'une requête, sur ses lignes rendues : après
    /// le tri, `limit` et la page. Le coût suit ce qui est rendu, jamais ce
    /// qui est parcouru. Une erreur arrête la lecture entière.
    fn ext_columns(&self, q: &Query, out: &mut [(Vec<Value>, Vec<Value>)]) -> Result<(), ExecError> {
        if !q.project.iter().any(|e| matches!(e, CExpr::Ext(..))) {
            return Ok(());
        }
        mark_impure();
        for (keys, row) in out {
            let mut at = q.sort.len();
            for (i, e) in q.project.iter().enumerate() {
                if let CExpr::Ext(func, args) = e {
                    let end = at + args.len();
                    row[i] = crate::ext::view_call(func, &keys[at..end], &self.ext_left)?;
                    at = end;
                }
            }
        }
        Ok(())
    }

    /// Évalue un opérande de comparaison : une mise à l'échelle se fait sur
    /// 128 bits, sans débordement (voir `Operand`).
    fn operand(&self, e: &CExpr, s: &mut Slots) -> Result<Operand, ExecError> {
        if let CExpr::Unary(UnOp::Scale(k), x) = e {
            return Ok(match self.eval(x, s)? {
                Value::Int(n) => Operand::Wide(i128::from(n) * i128::from(pow10(*k))),
                _ => Operand::Value(Value::Null),
            });
        }
        Ok(Operand::Value(self.eval(e, s)?))
    }

    /// Forme texte d'une valeur dans une concaténation : celle de l'API JSON
    /// (même formateur), la valeur d'une énumération lue dans le schéma.
    fn write_text(&self, v: &Value, ty: ColType, out: &mut String) {
        match (v, ty) {
            (Value::Enum(r), ColType::Enum(e)) => {
                if let Some(name) = self.schema.enums.get(e as usize).and_then(|x| x.1.get(*r as usize)) {
                    out.push_str(name);
                }
            }
            _ => write_text(v, ty, &[], out),
        }
    }

    fn all(&self, conds: &[CExpr], s: &mut Slots) -> Result<bool, ExecError> {
        for c in conds {
            if !truthy(&self.eval(c, s)?) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Bornes du parcours d'un index, ou `None` si aucune ligne ne peut
    /// correspondre (égalité avec `null`). Rend aussi le préfixe d'égalités.
    #[allow(clippy::type_complexity)]
    fn bounds(
        &self,
        idx: &IndexDef,
        eq: &[CExpr],
        lo: &Option<(CExpr, bool)>,
        hi: &Option<(CExpr, bool)>,
        starts: &Option<CExpr>,
        s: &mut Slots,
    ) -> Result<Option<(Vec<u8>, Vec<u8>, Option<Vec<u8>>)>, ExecError> {
        let mut prefix = Vec::with_capacity(32);
        for (i, e) in eq.iter().enumerate() {
            // Une égalité avec un nombre hors des 64 bits ne trouve rien.
            let Ok(v) = self.operand(e, s)?.narrow() else {
                return Ok(None);
            };
            let v = coerce(v, idx.cols[i].ty);
            if v.is_null() {
                return Ok(None);
            }
            encode_key_part(&mut prefix, &idx.cols[i], &v);
        }
        if let Some(e) = starts {
            // Les clés des textes qui commencent par cette valeur ont un
            // début commun : le parcours est exactement cet intervalle.
            let Value::Text(t) = self.eval(e, s)? else {
                return Ok(None);
            };
            let mut start = prefix.clone();
            encode_text_prefix(&mut start, &idx.cols[eq.len()], &t);
            let end = prefix_end(&start);
            return Ok(Some((prefix, start, end)));
        }
        if lo.is_none() && hi.is_none() {
            let end = prefix_end(&prefix);
            return Ok(Some((prefix.clone(), prefix, end)));
        }
        let kc = &idx.cols[eq.len()];
        let enc = |v: &Value| {
            let mut k = prefix.clone();
            encode_key_part(&mut k, kc, v);
            k
        };
        // Zone des valeurs non nulles de la colonne bornée.
        let mut vstart = prefix.clone();
        if kc.nullable {
            vstart.push(if kc.nulls_first { 0x01 } else { 0x00 });
        }
        let vend = prefix_end(&vstart);
        // `lower` : borne basse (`x >= b`), haute sinon. Une borne hors des
        // 64 bits (un `int` promu trop grand) est soit sans effet, soit
        // impossible à satisfaire : jamais un débordement.
        let mut bound = |b: &Option<(CExpr, bool)>, lower: bool| -> Result<Option<Option<(Value, bool)>>, ExecError> {
            Ok(match b {
                None => Some(None),
                Some((e, incl)) => match self.operand(e, s)?.narrow() {
                    Ok(v) => {
                        let v = coerce(v, kc.ty);
                        if v.is_null() { None } else { Some(Some((v, *incl))) }
                    }
                    Err(above) if above != lower => Some(None),
                    Err(_) => None,
                },
            })
        };
        let (Some(lo), Some(hi)) = (bound(lo, true)?, bound(hi, false)?) else {
            return Ok(None);
        };
        // En ordre décroissant, les rôles s'échangent dans l'espace des clés.
        let (lower, upper) = if kc.desc { (hi, lo) } else { (lo, hi) };
        let start = match lower {
            None => vstart,
            Some((v, true)) => enc(&v),
            Some((v, false)) => match prefix_end(&enc(&v)) {
                Some(k) => k,
                None => return Ok(None),
            },
        };
        let end = match upper {
            None => vend,
            Some((v, true)) => prefix_end(&enc(&v)),
            Some((v, false)) => Some(enc(&v)),
        };
        Ok(Some((prefix, start, end)))
    }

    /// Une table liée : conditions, puis suite de la jointure.
    fn bound_row(
        &self,
        q: &Query,
        i: usize,
        s: &mut Slots,
        leaf: &mut Leaf<'_, R>,
        matched: &mut bool,
        cursor: Option<&[u8]>,
    ) -> Result<bool, ExecError> {
        let st = &q.steps[i];
        if !self.all(&st.on, s)? {
            return Ok(true);
        }
        *matched = true;
        if !self.all(&st.post, s)? {
            return Ok(true);
        }
        self.step(q, i + 1, s, leaf, cursor)
    }

    /// Boucle imbriquée sur la table `i`. Rend `false` si le consommateur a
    /// demandé l'arrêt. `cursor` : reprise après cette clé (table menante
    /// d'une vue paginée seulement). Les tables lues avant la table menante
    /// (une ligne au plus chacune) le lui transmettent sans le lire.
    fn step(
        &self,
        q: &Query,
        i: usize,
        s: &mut Slots,
        leaf: &mut Leaf<'_, R>,
        cursor: Option<&[u8]>,
    ) -> Result<bool, ExecError> {
        if i == q.steps.len() {
            return leaf(self, s);
        }
        if q.page.is_some() && q.merge_source() == Some(i) {
            return self.merge_step(q, i, s, leaf, cursor);
        }
        let st = &q.steps[i];
        let t = &self.schema.tables[st.table];
        let mut matched = false;
        let mut go = true;
        // La table menante d'une vue paginée : son parcours reprend au
        // curseur, et sa clé d'index est celle du curseur suivant.
        let track = q.page.is_some() && i == q.lead();
        let (cursor, pass) = if track || q.page.is_none() {
            (cursor, None)
        } else {
            (None, cursor)
        };
        match &st.access {
            Access::Point { id } => {
                if let Value::Id(id) = coerce(self.eval(id, s)?, ColType::Id) {
                    let row = &mut s.rows[st.slot];
                    row.decoded = false;
                    if self.r.get(t.tree, &id.to_be_bytes(), &mut row.buf)? {
                        row.present = true;
                        row.table = st.table;
                        row.id = id;
                        self.read_one()?;
                        go = self.bound_row(q, i, s, leaf, &mut matched, pass)?;
                    }
                }
            }
            Access::Scan => {
                // Toute la table, dans l'ordre de la clé primaire. Le curseur
                // d'une vue paginée est la clé de la dernière ligne rendue.
                // À rebours (page précédente) : les lignes avant le curseur,
                // de la plus proche à la plus lointaine.
                let back = track && self.backward.get();
                let (lower, upper) = match cursor {
                    Some(c) if c.len() == 8 && back => (Bound::Unbounded, Bound::Excluded(c)),
                    Some(c) if c.len() == 8 => (Bound::Excluded(c), Bound::Unbounded),
                    Some(_) => return Err(ExecError::BadCursor),
                    None => (Bound::Unbounded, Bound::Unbounded),
                };
                let picked = self.preselect(q, i, s)?;
                let mut failure = None;
                let mut each = |k: &[u8], v: &[u8]| {
                    let Ok(idb) = <[u8; 8]>::try_from(k) else {
                        return Ok(true);
                    };
                    if track && !self.admit() {
                        go = false;
                        return Ok(false);
                    }
                    let row = &mut s.rows[st.slot];
                    row.decoded = false;
                    row.buf.clear();
                    row.buf.extend_from_slice(v);
                    row.present = true;
                    row.table = st.table;
                    row.id = u64::from_be_bytes(idb);
                    if let Err(e) = self.read_one() {
                        failure = Some(e);
                        return Ok(false);
                    }
                    if track {
                        s.lead_key.clear();
                        s.lead_key.extend_from_slice(k);
                    }
                    match self.bound_row(q, i, s, leaf, &mut matched, pass) {
                        Ok(cont) => {
                            go = cont;
                            Ok(cont)
                        }
                        Err(e) => {
                            failure = Some(e);
                            Ok(false)
                        }
                    }
                };
                if let Some(ids) = picked {
                    // Présélection : les seules lignes qui peuvent passer le
                    // filtre, dans l'ordre de la clé primaire.
                    let mut row = Vec::new();
                    let mut ordered: Box<dyn Iterator<Item = &u64>> = if back {
                        Box::new(ids.iter().rev())
                    } else {
                        Box::new(ids.iter())
                    };
                    for id in &mut ordered {
                        let k = id.to_be_bytes();
                        let inside = match cursor {
                            Some(c) if back => k.as_slice() < c,
                            Some(c) => k.as_slice() > c,
                            None => true,
                        };
                        if !inside || !self.r.get(t.tree, &k, &mut row)? {
                            continue;
                        }
                        if !each(&k, &row)? {
                            break;
                        }
                    }
                } else if back {
                    self.r.scan_rev(t.tree, lower, upper, &mut each)?;
                } else {
                    self.r.scan(t.tree, lower, upper, &mut each)?;
                }
                if let Some(e) = failure {
                    return Err(e);
                }
            }
            // Recherche et carte : ordre de pertinence ou de distance, sans
            // lecture à rebours. La vérification refuse leur page précédente.
            Access::Search { .. } if track && self.backward.get() => return Err(ExecError::BadCursor),
            Access::Search {
                search,
                eq,
                order,
                geo: Some(g),
                ..
            } => {
                go = self.geo_step(q, i, s, leaf, cursor, pass, track, &mut matched, *search, eq, g, *order)?;
            }
            Access::Search {
                search,
                eq,
                query,
                order,
                ..
            } => {
                go = self.search_step(
                    q,
                    i,
                    s,
                    leaf,
                    cursor,
                    pass,
                    track,
                    &mut matched,
                    *search,
                    eq,
                    query,
                    *order,
                )?;
            }
            Access::Range {
                index,
                eq,
                lo,
                hi,
                prefix: starts,
                ..
            } => {
                let idx = if st.counted {
                    &t.counts[*index]
                } else {
                    &t.indexes[*index]
                };
                if let Some((prefix, start, end)) = self.bounds(idx, eq, lo, hi, starts, s)? {
                    let back = track && self.backward.get();
                    let upper = match &end {
                        Some(e) => Bound::Excluded(e.as_slice()),
                        None => Bound::Unbounded,
                    };
                    let (lower, upper) = match cursor {
                        Some(c) => {
                            let in_range =
                                c.starts_with(&prefix) && c >= start.as_slice() && end.as_deref().is_none_or(|e| c < e);
                            if !in_range {
                                return Err(ExecError::BadCursor);
                            }
                            // À rebours : du début de l'intervalle jusqu'au
                            // curseur exclu, lu de la fin.
                            if back {
                                (Bound::Included(start.as_slice()), Bound::Excluded(c))
                            } else {
                                (Bound::Excluded(c), upper)
                            }
                        }
                        None => (Bound::Included(start.as_slice()), upper),
                    };
                    let picked = match self.preselect(q, i, s)? {
                        Some(ids) if self.shorter(idx, lower, upper, ids.len())? => None,
                        Some(ids) => Some(self.keyed(t, idx, &ids, lower, upper)?),
                        None => None,
                    };
                    let mut failure = None;
                    let mut each = |k: &[u8], v: &[u8]| {
                        if st.counted {
                            // Une entrée par valeur distincte de la clé, qui
                            // pèse ses lignes ; aucun `id` (le plan n'en lit
                            // pas, sauf `count(t.id)`, non nul).
                            let row = &mut s.rows[st.slot];
                            if row.vals.len() != t.cols.len() {
                                row.vals.clear();
                                row.vals.resize(t.cols.len(), Value::Null);
                            }
                            if !lingot_store::codec::decode_key(&idx.cols, k, &mut row.vals) {
                                return Ok(true);
                            }
                            row.vals[0] = Value::Id(0);
                            row.decoded = true;
                            row.present = true;
                            row.table = st.table;
                            row.id = 0;
                            if let Err(e) = self.read_one() {
                                failure = Some(e);
                                return Ok(false);
                            }
                            let prev = std::mem::replace(&mut s.weight, lingot_store::counts::decode_count(v));
                            let out = self.bound_row(q, i, s, leaf, &mut matched, pass);
                            s.weight = prev;
                            return match out {
                                Ok(cont) => {
                                    go = cont;
                                    Ok(cont)
                                }
                                Err(e) => {
                                    failure = Some(e);
                                    Ok(false)
                                }
                            };
                        }
                        let src = if idx.unique { v } else { &k[k.len().saturating_sub(8)..] };
                        let Ok(idb) = <[u8; 8]>::try_from(src) else {
                            return Ok(true);
                        };
                        if track && !self.admit() {
                            go = false;
                            return Ok(false);
                        }
                        let row = &mut s.rows[st.slot];
                        if st.index_only {
                            // La clé porte tout ce que la requête lit : ses
                            // colonnes sont relues telles quelles, sans aller
                            // chercher la ligne.
                            if row.vals.len() != t.cols.len() {
                                row.vals.clear();
                                row.vals.resize(t.cols.len(), Value::Null);
                            }
                            if !lingot_store::codec::decode_key(&idx.cols, k, &mut row.vals) {
                                return Ok(true);
                            }
                            row.vals[0] = Value::Id(u64::from_be_bytes(idb));
                            row.decoded = true;
                        } else {
                            row.decoded = false;
                            if !self.r.get(t.tree, &idb, &mut row.buf)? {
                                return Ok(true);
                            }
                        }
                        row.present = true;
                        row.table = st.table;
                        row.id = u64::from_be_bytes(idb);
                        if let Err(e) = self.read_one() {
                            failure = Some(e);
                            return Ok(false);
                        }
                        if track {
                            s.lead_key.clear();
                            s.lead_key.extend_from_slice(k);
                        }
                        match self.bound_row(q, i, s, leaf, &mut matched, pass) {
                            Ok(cont) => {
                                go = cont;
                                Ok(cont)
                            }
                            Err(e) => {
                                failure = Some(e);
                                Ok(false)
                            }
                        }
                    };
                    if let Some(keys) = picked {
                        // Présélection : les clés d'index des seules lignes
                        // qui peuvent passer le filtre, dans l'ordre de
                        // l'index.
                        let mut ordered: Box<dyn Iterator<Item = &(Vec<u8>, [u8; 8])>> = if back {
                            Box::new(keys.iter().rev())
                        } else {
                            Box::new(keys.iter())
                        };
                        for (k, idb) in &mut ordered {
                            let v: &[u8] = if idx.unique { idb } else { &[] };
                            if !each(k, v)? {
                                break;
                            }
                        }
                    } else if back {
                        self.r.scan_rev(idx.tree, lower, upper, &mut each)?;
                    } else {
                        self.r.scan(idx.tree, lower, upper, &mut each)?;
                    }
                    if let Some(e) = failure {
                        return Err(e);
                    }
                } else if cursor.is_some() {
                    return Err(ExecError::BadCursor);
                }
            }
        }
        if go && st.left && !matched {
            s.rows[st.slot].present = false;
            if self.all(&st.post, s)? {
                go = self.step(q, i + 1, s, leaf, None)?;
            }
        }
        Ok(go)
    }

    /// Page fusionnée (issue #12, `Query::merge`). La table `i` rend ses
    /// lignes (« ceux que je suis ») ; chacune ouvre un intervalle de
    /// l'index de la table menante `i + 1` (« leurs messages »), dans
    /// l'ordre de la vue. Les intervalles sont lus par morceaux et
    /// fusionnés par la fin de leurs clés, sans le préfixe d'égalités qui
    /// les distingue : c'est aussi le curseur. Une ligne atteinte par deux
    /// intervalles n'est rendue qu'une fois. Coût d'une page : une lecture
    /// d'index par ligne de la table `i`, puis les lignes de la page.
    fn merge_step(
        &self,
        q: &Query,
        i: usize,
        s: &mut Slots,
        leaf: &mut Leaf<'_, R>,
        cursor: Option<&[u8]>,
    ) -> Result<bool, ExecError> {
        let li = i + 1;
        let (src_slot, st) = (q.steps[i].slot, &q.steps[li]);
        let Access::Range {
            index,
            eq,
            lo,
            hi,
            prefix: starts,
            ..
        } = &st.access
        else {
            return Err(ExecError::BadCursor);
        };
        let t = &self.schema.tables[st.table];
        let idx = &t.indexes[*index];
        let back = self.backward.get();
        // Les intervalles : la table `i` lue seule, sans page.
        let mut head = q.clone();
        head.steps.truncate(li);
        head.page = None;
        head.merge = false;
        let mut runs: Vec<MergeRun> = Vec::new();
        self.step(
            &head,
            i,
            s,
            &mut |ex, s| {
                if let Some((prefix, start, end)) = ex.bounds(idx, eq, lo, hi, starts, s)? {
                    // Position de départ : le curseur, sous le préfixe de cet
                    // intervalle, ou son bord.
                    let pos = match cursor {
                        None if back => end.clone().map(|e| (e, true)),
                        None => Some((start.clone(), false)),
                        Some(c) => {
                            let mut k = prefix.clone();
                            k.extend_from_slice(c);
                            if back {
                                Some(match &end {
                                    Some(e) if k >= *e => (e.clone(), true),
                                    _ => (k, true),
                                })
                            } else if k < start {
                                Some((start.clone(), false))
                            } else {
                                Some((k, true))
                            }
                        }
                    };
                    runs.push(MergeRun {
                        row: s.rows[src_slot].clone(),
                        cut: prefix.len(),
                        start,
                        end,
                        pos,
                        buf: std::collections::VecDeque::new(),
                        done: false,
                        chunk: MERGE_FIRST_CHUNK,
                    });
                }
                Ok(true)
            },
            None,
        )?;
        // Tas des têtes d'intervalle, par fin de clé : la plus petite d'abord
        // à l'endroit, la plus grande à rebours.
        let mut heap: std::collections::BinaryHeap<(MergeKey, usize)> = std::collections::BinaryHeap::new();
        // Présélection par trigrammes de la table menée (retours de Notes
        // v0.2, 28 décembre 2026) : `lingot explain` l'annonçait, la page
        // fusionnée l'ignorait et parcourait chaque intervalle en entier
        // (360 ms pour un mot absent d'un carnet de 200 000 notes). Les clés
        // d'index des candidats se calculent une fois, puis chaque intervalle
        // en prend sa tranche.
        let picked = if runs.is_empty() {
            None
        } else {
            match self.preselect(q, li, s)? {
                Some(ids) => Some(self.keyed(t, idx, &ids, Bound::Unbounded, Bound::Unbounded)?),
                None => None,
            }
        };
        for (n, run) in runs.iter_mut().enumerate() {
            match &picked {
                Some(keys) => merge_picked(idx, run, keys, back),
                None => self.merge_fill(idx, run, back)?,
            }
            if let Some((k, _)) = run.buf.front() {
                heap.push((MergeKey::new(&k[run.cut..], back), n));
            }
        }
        let mut last: Option<Vec<u8>> = None;
        let mut matched = false;
        while let Some((key, n)) = heap.pop() {
            let run = &mut runs[n];
            let Some((k, v)) = run.buf.pop_front() else { continue };
            if run.buf.is_empty() && !run.done {
                self.merge_fill(idx, run, back)?;
            }
            if let Some((k2, _)) = run.buf.front() {
                heap.push((MergeKey::new(&k2[run.cut..], back), n));
            }
            let suffix = key.into_bytes();
            if last.as_deref() == Some(suffix.as_slice()) {
                continue;
            }
            let src = if idx.unique {
                v.as_slice()
            } else {
                &k[k.len().saturating_sub(8)..]
            };
            let Ok(idb) = <[u8; 8]>::try_from(src) else {
                continue;
            };
            if !self.admit() {
                return Ok(false);
            }
            s.rows[src_slot] = runs[n].row.clone();
            let row = &mut s.rows[st.slot];
            if st.index_only {
                if row.vals.len() != t.cols.len() {
                    row.vals.clear();
                    row.vals.resize(t.cols.len(), Value::Null);
                }
                if !lingot_store::codec::decode_key(&idx.cols, &k, &mut row.vals) {
                    continue;
                }
                row.vals[0] = Value::Id(u64::from_be_bytes(idb));
                row.decoded = true;
            } else {
                row.decoded = false;
                if !self.r.get(t.tree, &idb, &mut row.buf)? {
                    continue;
                }
            }
            row.present = true;
            row.table = st.table;
            row.id = u64::from_be_bytes(idb);
            self.read_one()?;
            s.lead_key.clear();
            s.lead_key.extend_from_slice(&suffix);
            last = Some(suffix);
            if !self.bound_row(q, li, s, leaf, &mut matched, None)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Lit le morceau suivant d'un intervalle de page fusionnée ; le morceau
    /// d'après est deux fois plus grand, jusqu'à `MERGE_MAX_CHUNK`.
    fn merge_fill(&self, idx: &IndexDef, run: &mut MergeRun, back: bool) -> Result<(), ExecError> {
        let Some((pos, excl)) = run.pos.take() else {
            run.done = true;
            return Ok(());
        };
        let want = run.chunk;
        run.chunk = (run.chunk * 2).min(MERGE_MAX_CHUNK);
        let mut got = 0usize;
        let buf = &mut run.buf;
        let mut collect = |k: &[u8], v: &[u8]| {
            buf.push_back((k.to_vec(), if idx.unique { v.to_vec() } else { Vec::new() }));
            got += 1;
            Ok(got < want)
        };
        if back {
            let upper = if excl {
                Bound::Excluded(pos.as_slice())
            } else {
                Bound::Included(pos.as_slice())
            };
            self.r
                .scan_rev(idx.tree, Bound::Included(run.start.as_slice()), upper, &mut collect)?;
        } else {
            let lower = if excl {
                Bound::Excluded(pos.as_slice())
            } else {
                Bound::Included(pos.as_slice())
            };
            let upper = match &run.end {
                Some(e) => Bound::Excluded(e.as_slice()),
                None => Bound::Unbounded,
            };
            self.r.scan(idx.tree, lower, upper, &mut collect)?;
        }
        if got < want {
            run.done = true;
        } else if let Some((k, _)) = run.buf.back() {
            run.pos = Some((k.clone(), true));
        }
        Ok(())
    }

    /// L'intervalle a-t-il moins de lignes que la présélection n'en a trouvé
    /// dans toute la table (#46) ? Une petite liste (`k.id = :id`) se lit
    /// alors comme écrite, au lieu des milliers de lignes qu'un texte
    /// fréquent désigne ailleurs. Au plus `n` clés voisines sont suivies ;
    /// peu de candidats ne valent pas le compte.
    fn shorter(&self, idx: &IndexDef, lower: Bound<&[u8]>, upper: Bound<&[u8]>, n: usize) -> Result<bool, ExecError> {
        const PER_READ: usize = 64;
        if n <= PER_READ {
            return Ok(false);
        }
        let mut seen = 0;
        self.r.scan(idx.tree, lower, upper, &mut |_, _| {
            seen += 1;
            Ok(seen < n)
        })?;
        for _ in 0..seen.div_ceil(PER_READ) {
            self.read_one()?;
        }
        Ok(seen < n)
    }

    /// Présélection par trigrammes de la table `i` (`Step::prefilter`) : les
    /// `id` des lignes qui peuvent satisfaire la condition de la vue, rangés
    /// en ordre croissant. `None` : pas de présélection, ou elle ne borne
    /// rien (terme libre vrai, motif vide, trop de lignes) ; le parcours se
    /// fait alors en entier.
    fn preselect(&self, q: &Query, i: usize, s: &mut Slots) -> Result<Option<Vec<u64>>, ExecError> {
        let st = &q.steps[i];
        let Some(pf) = &st.prefilter else {
            return Ok(None);
        };
        let t = &self.schema.tables[st.table];
        // Une vue paginée ou groupée sans tri en mémoire s'arrête à sa page.
        let page = if q.grouped || !q.sort.is_empty() {
            None
        } else {
            q.page_max.or(q.page).or(q.limit)
        };
        let cap = prefilter_cap(self.r.entries(t.tree)?, page);
        let mut out: Vec<u64> = Vec::new();
        for term in &pf.terms {
            match term {
                PreTerm::Free(e) => {
                    if truthy(&self.eval(e, s)?) {
                        return Ok(None);
                    }
                }
                PreTerm::Own {
                    search,
                    needle,
                    all: false,
                } => {
                    let Value::Text(n) = self.eval(needle, s)? else {
                        continue;
                    };
                    match crate::grams::candidates(self, t, &t.searches[*search], &n, cap)? {
                        Some(ids) => out.extend(ids),
                        None => return Ok(None),
                    }
                }
                // `contains_all` (issue #41) : les candidats de chaque mot,
                // intersectés. Un mot trop fréquent ne borne rien (la ligne
                // le vérifie) ; aucun mot qui borne : pas de présélection.
                PreTerm::Own {
                    search,
                    needle,
                    all: true,
                } => {
                    let Value::Text(n) = self.eval(needle, s)? else {
                        continue;
                    };
                    let mut kept: Option<Vec<u64>> = None;
                    for w in n.split_whitespace().take(CONTAINS_ALL_MAX_WORDS) {
                        let Some(ids) = crate::grams::candidates(self, t, &t.searches[*search], w, cap)? else {
                            continue;
                        };
                        kept = Some(match kept {
                            None => ids,
                            Some(mut a) => {
                                let mut j = 0;
                                a.retain(|x| {
                                    while j < ids.len() && ids[j] < *x {
                                        j += 1;
                                    }
                                    j < ids.len() && ids[j] == *x
                                });
                                a
                            }
                        });
                    }
                    match kept {
                        Some(ids) => out.extend(ids),
                        None => return Ok(None),
                    }
                }
                PreTerm::Prefix { via, prefix } => {
                    // `starts_with(x, null)` n'est vrai pour aucune ligne.
                    let Value::Text(p) = self.eval(prefix, s)? else {
                        continue;
                    };
                    let idx = &t.indexes[*via];
                    let mut start = Vec::with_capacity(p.len() + 2);
                    encode_text_prefix(&mut start, &idx.cols[0], &p);
                    let end = prefix_end(&start);
                    let upper = match &end {
                        Some(e) => Bound::Excluded(e.as_slice()),
                        None => Bound::Unbounded,
                    };
                    let mut failure = None;
                    let mut full = false;
                    self.r.scan(idx.tree, Bound::Included(&start), upper, &mut |k, v| {
                        if let Err(e) = self.read_one() {
                            failure = Some(e);
                            return Ok(false);
                        }
                        let src = if idx.unique { v } else { &k[k.len().saturating_sub(8)..] };
                        if let Ok(idb) = <[u8; 8]>::try_from(src) {
                            out.push(u64::from_be_bytes(idb));
                        }
                        full = out.len() > cap;
                        Ok(!full)
                    })?;
                    if let Some(e) = failure {
                        return Err(e);
                    }
                    if full {
                        return Ok(None);
                    }
                }
                PreTerm::Joined {
                    step,
                    search,
                    needle,
                    cond,
                    key,
                    via,
                } => {
                    let Value::Text(n) = self.eval(needle, s)? else {
                        continue;
                    };
                    let js = &q.steps[*step];
                    let jt = &self.schema.tables[js.table];
                    let Some(found) = crate::grams::candidates(self, jt, &jt.searches[*search], &n, cap)? else {
                        return Ok(None);
                    };
                    let idx = &t.indexes[*via];
                    let mut row = Vec::new();
                    let mut prefix = Vec::new();
                    let mut full = false;
                    for id in found {
                        self.read_one()?;
                        if !self.r.get(jt.tree, &id.to_be_bytes(), &mut row)? {
                            continue;
                        }
                        // Le `contains` exact, sur la ligne jointe seule.
                        s.bind(js.slot, js.table, id, &row);
                        let holds = truthy(&self.eval(cond, s)?);
                        let v = if *key == 0 {
                            Value::Id(id)
                        } else {
                            jt.layout.decode(&row, id).swap_remove(*key)
                        };
                        s.rows[js.slot].present = false;
                        let v = coerce(v, idx.cols[0].ty);
                        if !holds || v.is_null() {
                            continue;
                        }
                        prefix.clear();
                        encode_key_part(&mut prefix, &idx.cols[0], &v);
                        let end = prefix_end(&prefix);
                        let upper = match &end {
                            Some(e) => Bound::Excluded(e.as_slice()),
                            None => Bound::Unbounded,
                        };
                        let mut failure = None;
                        self.r.scan(idx.tree, Bound::Included(&prefix), upper, &mut |k, v| {
                            if let Err(e) = self.read_one() {
                                failure = Some(e);
                                return Ok(false);
                            }
                            let src = if idx.unique { v } else { &k[k.len().saturating_sub(8)..] };
                            if let Ok(idb) = <[u8; 8]>::try_from(src) {
                                out.push(u64::from_be_bytes(idb));
                            }
                            full = out.len() > cap;
                            Ok(!full)
                        })?;
                        if let Some(e) = failure {
                            return Err(e);
                        }
                        if full {
                            return Ok(None);
                        }
                    }
                }
            }
            if out.len() > cap {
                return Ok(None);
            }
        }
        out.sort_unstable();
        out.dedup();
        Ok(Some(out))
    }

    /// Les clés de l'index `idx` des lignes `ids` qui tombent dans
    /// l'intervalle du parcours, rangées, chacune avec son `id`.
    #[allow(clippy::type_complexity)]
    fn keyed(
        &self,
        t: &TableDef,
        idx: &IndexDef,
        ids: &[u64],
        lower: Bound<&[u8]>,
        upper: Bound<&[u8]>,
    ) -> Result<Vec<(Vec<u8>, [u8; 8])>, ExecError> {
        let mut out = Vec::with_capacity(ids.len());
        let mut row = Vec::new();
        let mut key = Vec::new();
        for id in ids {
            self.read_one()?;
            let idb = id.to_be_bytes();
            if !self.r.get(t.tree, &idb, &mut row)? {
                continue;
            }
            // Les seules colonnes de l'index, sans décoder la ligne.
            key.clear();
            let mut absent = false;
            for kc in &idx.cols {
                let v = t.layout.get(&row, *id, kc.col);
                absent |= idx.unique && v.is_null();
                encode_key_part(&mut key, kc, &v);
            }
            if absent {
                // Une ligne à colonne nulle n'est pas dans un index `unique`.
                continue;
            }
            if !idx.unique {
                key.extend_from_slice(&idb);
            }
            let k = key.as_slice();
            let above = match lower {
                Bound::Included(l) => k >= l,
                Bound::Excluded(l) => k > l,
                Bound::Unbounded => true,
            };
            let below = match upper {
                Bound::Included(u) => k <= u,
                Bound::Excluded(u) => k < u,
                Bound::Unbounded => true,
            };
            if above && below {
                out.push((key.clone(), idb));
            }
        }
        out.sort_unstable();
        Ok(out)
    }

    /// Recherche plein texte (`Access::Search`) sur la table `i` de la
    /// requête : les lignes trouvées, dans l'ordre de la vue, chacune liée
    /// puis passée à la suite de la jointure. Le curseur d'une vue paginée
    /// est l'`id` de la dernière ligne rendue (8 octets), précédé de son rang
    /// (4 octets) pour l'ordre de pertinence.
    #[allow(clippy::too_many_arguments)]
    fn search_step(
        &self,
        q: &Query,
        i: usize,
        s: &mut Slots,
        leaf: &mut Leaf<'_, R>,
        cursor: Option<&[u8]>,
        pass: Option<&[u8]>,
        track: bool,
        matched: &mut bool,
        search: usize,
        eq: &[CExpr],
        query: &CExpr,
        order: SearchOrder,
    ) -> Result<bool, ExecError> {
        let st = &q.steps[i];
        let t = &self.schema.tables[st.table];
        let def = &t.searches[search];
        let ranked = order == SearchOrder::Rank;
        let be8 = |b: &[u8]| <[u8; 8]>::try_from(b).map(u64::from_be_bytes);
        let resume: Option<(u32, u64)> = match cursor {
            None => None,
            Some(c) if !ranked && c.len() == 8 => Some((0, be8(c).map_err(|_| ExecError::BadCursor)?)),
            Some(c) if ranked && c.len() == 12 => Some((
                <[u8; 4]>::try_from(&c[..4])
                    .map(u32::from_be_bytes)
                    .map_err(|_| ExecError::BadCursor)?,
                be8(&c[4..]).map_err(|_| ExecError::BadCursor)?,
            )),
            Some(_) => return Err(ExecError::BadCursor),
        };
        // Partition : comme le préfixe d'égalités d'un index.
        let mut part = Vec::with_capacity(32);
        let mut empty = false;
        for (k, e) in eq.iter().enumerate() {
            let Ok(v) = self.operand(e, s)?.narrow() else {
                empty = true;
                break;
            };
            let v = coerce(v, def.part[k].ty);
            if v.is_null() {
                empty = true;
                break;
            }
            encode_key_part(&mut part, &def.part[k], &v);
        }
        let parsed = match self.eval(query, s)? {
            Value::Text(text) => match lingot_store::search::parse_query(&text) {
                Ok(p) => p,
                Err(()) => return Err(ExecError::Failed("too_costly".into())),
            },
            _ => None,
        };
        let Some(parsed) = parsed.filter(|_| !empty) else {
            return if cursor.is_some() {
                Err(ExecError::BadCursor)
            } else {
                Ok(true)
            };
        };
        let mut finder = crate::search::Finder::new(self, t, def, &part, &parsed, ranked)?;
        let mut row = Vec::new();
        // Une ligne trouvée : liée, puis la suite de la jointure.
        let mut emit = |id: u64, rank: u32, loaded: Option<&[u8]>, s: &mut Slots| -> Result<Option<bool>, ExecError> {
            if track && !self.admit() {
                return Ok(Some(false));
            }
            let slot = &mut s.rows[st.slot];
            slot.decoded = false;
            match loaded {
                Some(r) => {
                    slot.buf.clear();
                    slot.buf.extend_from_slice(r);
                }
                None => {
                    self.read_one()?;
                    if !self.r.get(t.tree, &id.to_be_bytes(), &mut slot.buf)? {
                        return Ok(None);
                    }
                }
            }
            slot.present = true;
            slot.table = st.table;
            slot.id = id;
            if track {
                s.lead_key.clear();
                if ranked {
                    s.lead_key.extend_from_slice(&rank.to_be_bytes());
                }
                s.lead_key.extend_from_slice(&id.to_be_bytes());
            }
            Ok(Some(self.bound_row(q, i, s, leaf, matched, pass)?))
        };
        if ranked {
            // Toutes les lignes trouvées, puis classées : rang décroissant,
            // puis `id` décroissant.
            let mut all: Vec<(u32, u64)> = Vec::new();
            let mut target = u64::MAX;
            while let Some((id, rank, _)) = finder.next(self, target, &mut row)? {
                all.push((rank, id));
                let Some(t) = id.checked_sub(1) else { break };
                target = t;
            }
            all.sort_unstable_by(|a, b| b.cmp(a));
            let from = resume.map_or(0, |c| all.partition_point(|e| *e >= c));
            for &(rank, id) in &all[from..] {
                if let Some(false) = emit(id, rank, None, s)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        let mut target = match resume {
            None => u64::MAX,
            Some((_, id)) => match id.checked_sub(1) {
                Some(t) => t,
                None => return Ok(true),
            },
        };
        while let Some((id, rank, loaded)) = finder.next(self, target, &mut row)? {
            if let Some(false) = emit(id, rank, loaded.then_some(row.as_slice()), s)? {
                return Ok(false);
            }
            let Some(t) = id.checked_sub(1) else { break };
            target = t;
        }
        Ok(true)
    }

    /// Recherche géographique (`Access::Search` avec `geo`) sur la table `i`
    /// de la requête : les lignes de la zone, dans l'ordre de la vue,
    /// chacune liée (avec sa distance pour `within`) puis passée à la suite
    /// de la jointure. Curseur : l'`id` de la dernière ligne rendue (8
    /// octets), précédé de sa distance en mètres (8 octets) pour l'ordre par
    /// distance.
    #[allow(clippy::too_many_arguments)]
    fn geo_step(
        &self,
        q: &Query,
        i: usize,
        s: &mut Slots,
        leaf: &mut Leaf<'_, R>,
        cursor: Option<&[u8]>,
        pass: Option<&[u8]>,
        track: bool,
        matched: &mut bool,
        search: usize,
        eq: &[CExpr],
        g: &GeoQuery,
        order: SearchOrder,
    ) -> Result<bool, ExecError> {
        let st = &q.steps[i];
        let t = &self.schema.tables[st.table];
        let def = &t.searches[search];
        let by_distance = order == SearchOrder::Distance;
        let be8 = |b: &[u8]| {
            <[u8; 8]>::try_from(b)
                .map(u64::from_be_bytes)
                .map_err(|_| ExecError::BadCursor)
        };
        let resume: Option<(u64, u64)> = match cursor {
            None => None,
            Some(c) if by_distance && c.len() == 16 => Some((be8(&c[..8])?, be8(&c[8..])?)),
            Some(c) if !by_distance && c.len() == 8 => Some((0, be8(c)?)),
            Some(_) => return Err(ExecError::BadCursor),
        };
        let mut part = Vec::with_capacity(32);
        let mut empty = false;
        for (k, e) in eq.iter().enumerate() {
            let Ok(v) = self.operand(e, s)?.narrow() else {
                empty = true;
                break;
            };
            let v = coerce(v, def.part[k].ty);
            if v.is_null() {
                empty = true;
                break;
            }
            encode_key_part(&mut part, &def.part[k], &v);
        }
        let mut vals: Vec<(i64, u8)> = Vec::with_capacity(g.args.len());
        for (e, &scale) in g.args.iter().zip(&g.scales) {
            match self.eval(e, s)? {
                Value::Int(n) => vals.push((n, scale)),
                _ => empty = true,
            }
        }
        if empty {
            return if cursor.is_some() {
                Err(ExecError::BadCursor)
            } else {
                Ok(true)
            };
        }
        let area = crate::geo::Area::new(g.shape, &vals)?;
        let (lat_s, lon_s) = (
            lingot_store::geo::scale_of(t, def.cols[0]),
            lingot_store::geo::scale_of(t, def.cols[1]),
        );
        let (center, r_m) = match area {
            crate::geo::Area::Circle { lat, lon, r_m } => (Some((lat, lon)), r_m),
            crate::geo::Area::Rect { .. } => (None, 0),
        };
        // Distance d'un point au centre, en mètres.
        let dist = |lat: i64, lon: i64| -> u64 {
            match center {
                Some((clat, clon)) => lingot_store::geo::distance_m(
                    clat,
                    clon,
                    lingot_store::geo::degrees(lat, lat_s),
                    lingot_store::geo::degrees(lon, lon_s),
                ),
                None => 0,
            }
        };
        // Une ligne trouvée : chargée, liée, puis la suite de la jointure.
        let mut emit = |id: u64, d: u64, s: &mut Slots| -> Result<Option<bool>, ExecError> {
            if track && !self.admit() {
                return Ok(Some(false));
            }
            let slot = &mut s.rows[st.slot];
            slot.decoded = false;
            self.read_one()?;
            if !self.r.get(t.tree, &id.to_be_bytes(), &mut slot.buf)? {
                return Ok(None);
            }
            slot.present = true;
            slot.table = st.table;
            slot.id = id;
            slot.dist = d as i64;
            if track {
                s.lead_key.clear();
                if by_distance {
                    s.lead_key.extend_from_slice(&d.to_be_bytes());
                }
                s.lead_key.extend_from_slice(&id.to_be_bytes());
            }
            Ok(Some(self.bound_row(q, i, s, leaf, matched, pass)?))
        };
        if !by_distance {
            // Toute la zone, puis des plus récentes aux plus anciennes.
            let mut found: Vec<(u64, u64)> = Vec::new();
            let ranges = lingot_store::geo::cover(&area.boxes(r_m));
            crate::geo::scan(self, def.tree, &part, &ranges, &mut |id, lat, lon| {
                if resume.is_some_and(|(_, c)| id >= c) {
                    return;
                }
                if center.is_some() {
                    let d = dist(lat, lon);
                    if d <= r_m {
                        found.push((id, d));
                    }
                } else if area.rect_has((lat, lat_s), (lon, lon_s)) {
                    found.push((id, 0));
                }
            })?;
            found.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
            for &(id, d) in &found {
                if let Some(false) = emit(id, d, s)? {
                    return Ok(false);
                }
            }
            return Ok(true);
        }
        // Par distance : disques de rayon croissant ; chacun rend les lignes
        // au-delà du précédent (un anneau), rangées par (distance, `id`).
        let resume_d = resume.map_or(0, |c| c.0);
        if resume_d > r_m {
            return Ok(true);
        }
        let mut r = crate::geo::first_ring(r_m, resume_d);
        let mut inner: Option<u64> = None;
        let mut found_any = false;
        loop {
            let mut found: Vec<(u64, u64)> = Vec::new();
            let ranges = lingot_store::geo::cover(&area.boxes(r));
            crate::geo::scan(self, def.tree, &part, &ranges, &mut |id, lat, lon| {
                let d = dist(lat, lon);
                if d <= r && inner.is_none_or(|p| d > p) && resume.is_none_or(|c| (d, id) > c) {
                    found.push((d, id));
                }
            })?;
            found.sort_unstable();
            found_any |= !found.is_empty();
            for &(d, id) in &found {
                if let Some(false) = emit(id, d, s)? {
                    return Ok(false);
                }
            }
            if r >= r_m {
                return Ok(true);
            }
            inner = Some(r);
            r = crate::geo::next_ring(r, r_m, found_any);
        }
    }

    /// Parcourt la requête depuis sa première source : la première table,
    /// ou chaque valeur de la suite `generate_series` qui la mène.
    fn drive(
        &self,
        q: &Query,
        s: &mut Slots,
        leaf: &mut Leaf<'_, R>,
        cursor: Option<&[u8]>,
    ) -> Result<bool, ExecError> {
        let Some(g) = &q.series else {
            return self.step(q, 0, s, leaf, cursor);
        };
        // Une suite n'a pas de curseur.
        if cursor.is_some() {
            return Err(ExecError::BadCursor);
        }
        if let Some(each) = &g.each {
            return self.json_each(q, g, each, s, leaf);
        }
        let int = |v: Value| match v {
            Value::Int(n) => Ok(n),
            _ => Err(overflow()),
        };
        let first = int(self.eval(&g.first, s)?)?;
        let last = int(self.eval(&g.last, s)?)?;
        let step = match &g.step {
            Some(e) => int(self.eval(e, s)?)?,
            None => 1,
        };
        if step <= 0 {
            return Err(overflow());
        }
        if first > last {
            return Ok(true);
        }
        // Nombre de valeurs, sans débordement : bornes incluses.
        let count = (i128::from(last) - i128::from(first)) / i128::from(step) + 1;
        if count > i128::from(SERIES_MAX_VALUES) {
            return Err(overflow());
        }
        let mut value = first;
        for n in 0..count {
            if n > 0 {
                // Ne déborde pas : `value + step <= last`.
                value += step;
            }
            s.rows[g.slot].id = value as u64;
            if self.all(&g.filter, s)? && !self.step(q, 0, s, leaf, None)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Mène la requête par les éléments d'un tableau JSON : document lu une
    /// fois, aucune ligne s'il est nul ou si le pointeur ne désigne pas un
    /// tableau. Au-delà de `JSON_EACH_MAX_ROWS` éléments, l'exécution échoue
    /// (`too_costly`) avant d'en lire un. Chaque élément compte comme une
    /// ligne lue dans le budget.
    fn json_each(
        &self,
        q: &Query,
        g: &Series,
        each: &JsonEach,
        s: &mut Slots,
        leaf: &mut Leaf<'_, R>,
    ) -> Result<bool, ExecError> {
        use lingot_syntax::json::{self, Json};
        let Value::Text(doc) = self.eval(&each.doc, s)? else {
            return Ok(true);
        };
        self.json_spend(doc.len())?;
        let Some(root) = json::parse(doc.as_bytes()) else {
            return Ok(true);
        };
        let Some(Json::Arr(items)) = root.at(&each.tokens) else {
            return Ok(true);
        };
        if items.len() > JSON_EACH_MAX_ROWS {
            return Err(ExecError::Failed("too_costly".into()));
        }
        let mut text = String::new();
        for (i, item) in items.iter().enumerate() {
            self.read_one()?;
            text.clear();
            item.write(&mut text);
            let row = &mut s.rows[g.slot];
            row.present = true;
            row.id = i as u64;
            row.decoded = false;
            row.buf.clear();
            row.buf.extend_from_slice(text.as_bytes());
            if self.all(&g.filter, s)? && !self.step(q, 0, s, leaf, None)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Parcourt les lignes d'une requête sans les projeter (mises à jour et
    /// suppressions).
    pub fn for_each(&self, q: &Query, s: &mut Slots, f: &mut dyn FnMut(&Slots) -> bool) -> Result<(), ExecError> {
        if self.all(&q.pre, s)? {
            self.drive(q, s, &mut |_, s| Ok(f(s)), None)?;
        }
        Ok(())
    }

    /// Parcourt un morceau d'une requête à curseur (`q.page`) : au plus
    /// `rows` lignes de sa table menante, après `cursor`. `f` reçoit chaque
    /// ligne complète (jointures et filtres passés). Rend le nombre de lignes
    /// lues dans la table menante, qu'elles aient passé les filtres ou non :
    /// moins que `rows`, le parcours est fini ; sinon `s.lead_key()` est le
    /// curseur de la suite.
    #[allow(clippy::type_complexity)]
    pub fn chunk(
        &self,
        q: &Query,
        s: &mut Slots,
        cursor: Option<&[u8]>,
        rows: u64,
        f: &mut dyn FnMut(&Exec<'_, R>, &mut Slots) -> Result<(), ExecError>,
    ) -> Result<u64, ExecError> {
        if q.page.is_none() || !self.all(&q.pre, s)? {
            return Ok(0);
        }
        self.pace.set(Some(rows));
        let done = self.drive(q, s, &mut |ex, s| f(ex, s).map(|()| true), cursor);
        let left = self.pace.replace(None).unwrap_or(0);
        done?;
        Ok(rows - left)
    }

    pub fn exists(&self, q: &Query, s: &mut Slots) -> Result<bool, ExecError> {
        if !self.all(&q.pre, s)? {
            return Ok(false);
        }
        let mut found = false;
        self.drive(
            q,
            s,
            &mut |_, _| {
                found = true;
                Ok(false)
            },
            None,
        )?;
        Ok(found)
    }

    /// Exécute une requête et rend ses lignes projetées.
    pub fn query(&self, q: &Query, s: &mut Slots, cursor: Option<&[u8]>) -> Result<Rows, ExecError> {
        self.query_sized(q, s, cursor, q.page)
    }

    /// Comme `query`, avec la taille de page `page` à la place de `q.page` :
    /// celle que l'appelant d'une vue `page n max m` a demandée. `page` est
    /// `Some` si et seulement si `q.page` l'est.
    pub fn query_sized(
        &self,
        q: &Query,
        s: &mut Slots,
        cursor: Option<&[u8]>,
        page: Option<u64>,
    ) -> Result<Rows, ExecError> {
        self.query_dir(q, s, cursor, page, false)
    }

    /// Page précédente d'une requête paginée (tranche 4) : les `page`
    /// lignes qui précèdent `cursor` dans l'ordre de la vue, sous les mêmes
    /// conditions et la même règle, rendues dans l'ordre de la vue. Quand
    /// le début est atteint avant une page pleine, c'est la première page
    /// qui est rendue (lue à l'endroit, sans curseur) : elle est pleine, et
    /// elle n'a pas de page précédente.
    pub fn query_before(&self, q: &Query, s: &mut Slots, cursor: &[u8], page: u64) -> Result<Rows, ExecError> {
        if q.page.is_none() || q.grouped || q.series.is_some() {
            return Err(ExecError::BadCursor);
        }
        let back = self.query_dir(q, s, Some(cursor), Some(page), true)?;
        if back.prev_cursor.is_none() && (back.rows.len() as u64) < page {
            return self.query_dir(q, s, None, Some(page), false);
        }
        Ok(back)
    }

    fn query_dir(
        &self,
        q: &Query,
        s: &mut Slots,
        cursor: Option<&[u8]>,
        page: Option<u64>,
        backward: bool,
    ) -> Result<Rows, ExecError> {
        self.backward.set(backward);
        let out = self.query_run(q, s, cursor, page, backward);
        self.backward.set(false);
        out
    }

    fn query_run(
        &self,
        q: &Query,
        s: &mut Slots,
        cursor: Option<&[u8]>,
        page: Option<u64>,
        backward: bool,
    ) -> Result<Rows, ExecError> {
        let pre = self.all(&q.pre, s)?;
        if q.grouped {
            return self.grouped(q, s, pre);
        }
        let mut skip = if q.page.is_some() && !backward {
            self.skip.replace(0)
        } else {
            0
        };
        // #39 : taille calculée et lignes sautées d'un `array(...)`, jugées
        // sur la ligne extérieure. L'ordre est celui d'un index : les lignes
        // sautées ne sont pas projetées, et comptent au budget de lecture.
        let mut limit = q.limit;
        if let Some(e) = &q.limit_by {
            match self.eval(e, s)? {
                Value::Int(n) if n >= 1 && q.limit.is_some_and(|m| n as u64 <= m) => limit = Some(n as u64),
                _ => return Err(ExecError::Failed("invalid_param".into())),
            }
        }
        if let Some(e) = &q.offset {
            match self.eval(e, s)? {
                Value::Int(n) if n >= 0 => skip = n as u64,
                _ => return Err(ExecError::Failed("invalid_param".into())),
            }
        }
        let skipped = skip > 0;
        let mut out: Vec<(Vec<Value>, Vec<Value>)> = Vec::new();
        let mut next_cursor = None;
        let mut prev_cursor = None;
        if pre {
            let sorted = !q.sort.is_empty();
            let mut last_key: Vec<u8> = Vec::new();
            let mut first_key: Option<Vec<u8>> = None;
            let mut more = false;
            self.drive(
                q,
                s,
                &mut |ex, s| {
                    if skip > 0 {
                        skip -= 1;
                        return Ok(true);
                    }
                    if let Some(p) = page
                        && out.len() as u64 >= p
                    {
                        more = true;
                        return Ok(false);
                    }
                    let mut keys = Vec::with_capacity(q.sort.len());
                    for k in &q.sort {
                        keys.push(ex.eval(&k.expr, s)?);
                    }
                    let row = ex.project(q, s, &mut keys)?;
                    out.push((keys, row));
                    // Tri en mémoire borné par `limit` : on ne garde que les
                    // meilleures lignes vues, pas toute la lecture.
                    if sorted
                        && let Some(l) = limit
                        && out.len() >= (l as usize).saturating_mul(2).max(1024)
                    {
                        sort_rows(&mut out, &q.sort);
                        out.truncate(l as usize);
                    }
                    if q.page.is_some() {
                        if first_key.is_none() {
                            first_key = Some(s.lead_key.clone());
                        }
                        last_key.clear();
                        last_key.extend_from_slice(&s.lead_key);
                        return Ok(true);
                    }
                    Ok(sorted || limit.is_none_or(|l| (out.len() as u64) < l))
                },
                cursor,
            )?;
            if backward {
                // Lues à rebours : la première lue est la dernière montrée.
                out.reverse();
                next_cursor = first_key;
                if more {
                    prev_cursor = Some(last_key);
                }
            } else {
                if more {
                    next_cursor = Some(last_key);
                }
                // Une page lue après un curseur, ou après des lignes
                // sautées (page numérotée), a des lignes avant elle.
                if cursor.is_some() || (skipped && first_key.is_some()) {
                    prev_cursor = first_key;
                }
            }
            if sorted {
                sort_rows(&mut out, &q.sort);
            }
        } else if cursor.is_some() {
            // Le curseur est contrôlé même si la requête est vide d'avance.
            self.drive(q, s, &mut |_, _| Ok(false), cursor)?;
        }
        if let Some(l) = limit {
            out.truncate(l as usize);
        }
        self.ext_columns(q, &mut out)?;
        Ok(Rows {
            rows: out.into_iter().map(|r| r.1).collect(),
            next_cursor,
            prev_cursor,
        })
    }

    /// Une requête groupée part d'un poids de 1 : une sous-requête évaluée
    /// pendant le parcours compté d'une autre (dans l'argument d'un agrégat)
    /// ne compte pas ses lignes au poids de l'entrée extérieure, et le rend
    /// intact en sortant.
    fn grouped(&self, q: &Query, s: &mut Slots, pre: bool) -> Result<Rows, ExecError> {
        let outer = std::mem::replace(&mut s.weight, 1);
        let out = self.grouped_at(q, s, pre);
        s.weight = outer;
        out
    }

    fn grouped_at(&self, q: &Query, s: &mut Slots, pre: bool) -> Result<Rows, ExecError> {
        let new_accs = || -> Vec<Acc> {
            q.aggs
                .iter()
                .map(|a| match a.func {
                    AggFunc::CountStar | AggFunc::Count => Acc::Count(0),
                    AggFunc::Sum => Acc::Sum(None),
                    AggFunc::Min | AggFunc::Max => Acc::Best(Value::Null),
                })
                .collect()
        };
        let mut groups: Vec<(Vec<Value>, Vec<Acc>)> = Vec::new();
        let mut index: HashMap<Vec<u8>, usize> = HashMap::new();
        let mut kb = Vec::new();
        // Clé de groupe tirée des seules tables d'avant la dernière (issue
        // #29) : `group by l.id, l.name` au-dessus de `left join tasks t`.
        // Elle ne change qu'avec les lignes de ces tables : son groupe est
        // retrouvé par leurs `id` au lieu d'être réévalué (et le nom de la
        // liste recopié) pour chaque tâche.
        let outer: Option<Vec<usize>> = match q.steps.last() {
            Some(last) if q.steps.len() > 1 && q.series.is_none() && !q.group_by.is_empty() => {
                let mut slots = Vec::new();
                let ok = q.group_by.iter().all(|g| match g {
                    CExpr::Col { slot, .. } if *slot != last.slot => {
                        if !slots.contains(slot) {
                            slots.push(*slot);
                        }
                        true
                    }
                    _ => false,
                });
                ok.then_some(slots)
            }
            _ => None,
        };
        let mut seen: Vec<(bool, u64)> = Vec::new();
        let mut sig: Vec<(bool, u64)> = Vec::new();
        let mut last_gi: Option<usize> = None;
        if pre {
            self.drive(
                q,
                s,
                &mut |ex, s| {
                    // Sans `group by`, un seul groupe : ni clé ni table.
                    let gi = if q.group_by.is_empty() {
                        if groups.is_empty() {
                            groups.push((Vec::new(), new_accs()));
                        }
                        0
                    } else if let Some(gi) = outer.as_ref().and_then(|slots| {
                        sig.clear();
                        sig.extend(slots.iter().map(|&sl| (s.rows[sl].present, s.rows[sl].id)));
                        last_gi.filter(|_| sig == seen)
                    }) {
                        gi
                    } else {
                        let mut keys = Vec::with_capacity(q.group_by.len());
                        kb.clear();
                        for g in &q.group_by {
                            let v = ex.eval(g, s)?;
                            group_bytes(&v, &mut kb);
                            keys.push(v);
                        }
                        let gi = match index.get(&kb) {
                            Some(gi) => *gi,
                            None => {
                                index.insert(kb.clone(), groups.len());
                                groups.push((keys, new_accs()));
                                groups.len() - 1
                            }
                        };
                        if outer.is_some() {
                            std::mem::swap(&mut seen, &mut sig);
                            last_gi = Some(gi);
                        }
                        gi
                    };
                    for (ai, a) in q.aggs.iter().enumerate() {
                        if let Some(f) = &a.filter
                            && !truthy(&ex.eval(f, s)?)
                        {
                            continue;
                        }
                        let v = match &a.arg {
                            Some(e) => ex.eval(e, s)?,
                            None => Value::Bool(true),
                        };
                        if v.is_null() {
                            continue;
                        }
                        match (&mut groups[gi].1[ai], a.func) {
                            (Acc::Count(n), _) => *n += s.weight,
                            (Acc::Sum(t), _) => {
                                if let Value::Int(n) = v {
                                    *t = Some(
                                        t.unwrap_or(0)
                                            .saturating_add(i128::from(n).saturating_mul(i128::from(s.weight))),
                                    );
                                }
                            }
                            (Acc::Best(b), f) => {
                                let better = match compare(&v, b) {
                                    None => true,
                                    Some(o) => {
                                        o == if f == AggFunc::Min {
                                            Ordering::Less
                                        } else {
                                            Ordering::Greater
                                        }
                                    }
                                };
                                if better {
                                    *b = v;
                                }
                            }
                        }
                    }
                    Ok(true)
                },
                None,
            )?;
        }
        if groups.is_empty() && q.group_by.is_empty() {
            groups.push((Vec::new(), new_accs()));
        }
        let mut out = Vec::with_capacity(groups.len());
        for (keys, accs) in groups {
            s.gkeys = keys;
            s.gaggs = accs
                .into_iter()
                .map(|a| match a {
                    Acc::Count(n) => Ok(Value::Int(n as i64)),
                    Acc::Sum(t) => match t {
                        None => Ok(Value::Null),
                        Some(t) => i64::try_from(t).map(Value::Int).map_err(|_| overflow()),
                    },
                    Acc::Best(v) => Ok(v),
                })
                .collect::<Result<_, ExecError>>()?;
            let mut sk = Vec::with_capacity(q.sort.len());
            for k in &q.sort {
                sk.push(self.eval(&k.expr, s)?);
            }
            let row = self.project(q, s, &mut sk)?;
            out.push((sk, row));
        }
        sort_rows(&mut out, &q.sort);
        if let Some(l) = q.limit {
            out.truncate(l as usize);
        }
        self.ext_columns(q, &mut out)?;
        Ok(Rows {
            rows: out.into_iter().map(|r| r.1).collect(),
            next_cursor: None,
            prev_cursor: None,
        })
    }
}

/// Marque d'un curseur de page précédente passé au moteur : le serveur
/// l'écrit devant le curseur qu'il a ouvert (signé pour une lecture à
/// rebours). Hors de l'alphabet base64url : jamais le début d'un curseur.
pub const BEFORE: &str = "~";

/// Résultat d'une vue.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewResult {
    pub rows: Vec<Vec<Value>>,
    pub next_cursor: Option<String>,
    /// Curseur de la page précédente (tranche 4), à lire à rebours.
    pub prev_cursor: Option<String>,
    pub rows_read: u64,
}

/// Mots que `contains_all` accepte au plus (issue #11).
pub const CONTAINS_ALL_MAX_WORDS: usize = 16;

/// Vérifie une règle d'accès ; avec `else not_found` (issue #11), un refus
/// de la condition se dit comme une ligne absente.
pub fn check_rule<R: Reader>(
    ex: &Exec<'_, R>,
    policy: &Policy,
    not_found: bool,
    unless: Option<&CExpr>,
    s: &mut Slots,
) -> Result<(), ExecError> {
    match check_policy(ex, policy, s) {
        Err(ExecError::Forbidden) if not_found => Err(refusal(ex, unless, s)?),
        r => r,
    }
}

/// Le refus d'une règle `else not_found` : 404, sauf quand la garde d'un
/// `<garde> else not_found and <suite>` tient (issue #40) : l'appelant voit
/// la ligne, et c'est son rôle qui manque, 403.
pub fn refusal<R: Reader>(ex: &Exec<'_, R>, unless: Option<&CExpr>, s: &mut Slots) -> Result<ExecError, ExecError> {
    match unless {
        Some(g) if truthy(&ex.eval(g, s)?) => Ok(ExecError::Forbidden),
        _ => Ok(ExecError::NotFound),
    }
}

/// Vérifie une règle d'accès.
pub fn check_policy<R: Reader>(ex: &Exec<'_, R>, policy: &Policy, s: &mut Slots) -> Result<(), ExecError> {
    if !matches!(policy, Policy::Public) {
        mark_caller_read();
    }
    match policy {
        Policy::Public => Ok(()),
        Policy::Authenticated => ex.user.map(|_| ()).ok_or(ExecError::Unauthenticated),
        Policy::Expr(e) => {
            // Issue #5 : une règle qui lit `session.visitor` se juge pour
            // tout appelant, compte ou non.
            if ex.user.is_none() && !policy.admits_anonymous() {
                return Err(ExecError::Unauthenticated);
            }
            if truthy(&ex.eval(e, s)?) {
                Ok(())
            } else {
                Err(ExecError::Forbidden)
            }
        }
        // Sans le secret, une unité `operator` n'existe pas.
        Policy::Operator => {
            if ex.operator {
                Ok(())
            } else {
                Err(ExecError::NotFound)
            }
        }
    }
}

/// Exécute une vue : règle d'accès, conditions d'entrée (`check`), puis
/// requête. `params` a un élément par paramètre de la vue. Une vue `returns
/// one` vide rend `NotFound` ; un `check` qui ne vaut pas `true` rend
/// `Failed(code)`, dont `View::status_of` donne le statut.
pub fn run_view<R: Reader>(
    schema: &Schema,
    r: &R,
    view: &View,
    params: &[Value],
    user: Option<u64>,
    cursor: Option<&str>,
    now: i64,
) -> Result<ViewResult, ExecError> {
    view_as(schema, r, view, params, user, false, cursor, None, now, None)
}

/// Appelant d'une vue : un utilisateur (ou personne), ou l'opérateur, dont
/// le secret a été vérifié.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caller {
    User(Option<u64>),
    Operator,
}

/// Comme `run_view` ou `run_view_operator`, avec la taille de page demandée
/// par l'appelant (`limit`) : `None` vaut la taille déclarée. Une valeur hors
/// de `1..=max`, ou donnée à une vue sans `page n max m`, rend
/// `Failed("invalid_param")` : le serveur la refuse avant, avec le nom du
/// paramètre.
#[allow(clippy::too_many_arguments)]
pub fn run_view_sized<R: Reader>(
    schema: &Schema,
    r: &R,
    view: &View,
    params: &[Value],
    caller: Caller,
    cursor: Option<&str>,
    limit: Option<u64>,
    now: i64,
) -> Result<ViewResult, ExecError> {
    let (user, operator) = match caller {
        Caller::User(u) => (u, false),
        Caller::Operator => (None, true),
    };
    view_as(schema, r, view, params, user, operator, cursor, limit, now, None)
}

/// Comme `run_view_sized`, les lectures étant comptées dans `spent` : les
/// vues d'une même page partagent un seul budget de lecture.
#[allow(clippy::too_many_arguments)]
pub fn run_view_sharing<R: Reader>(
    schema: &Schema,
    r: &R,
    view: &View,
    params: &[Value],
    caller: Caller,
    cursor: Option<&str>,
    limit: Option<u64>,
    now: i64,
    spent: &Cell<u64>,
) -> Result<ViewResult, ExecError> {
    let (user, operator) = match caller {
        Caller::User(u) => (u, false),
        Caller::Operator => (None, true),
    };
    view_as(schema, r, view, params, user, operator, cursor, limit, now, Some(spent))
}

/// Exécute une vue pour l'opérateur : l'appelant a vérifié le secret. Sans
/// utilisateur ; une vue dont la règle n'est pas `operator` reste soumise à
/// sa règle.
pub fn run_view_operator<R: Reader>(
    schema: &Schema,
    r: &R,
    view: &View,
    params: &[Value],
    cursor: Option<&str>,
    now: i64,
) -> Result<ViewResult, ExecError> {
    view_as(schema, r, view, params, None, true, cursor, None, now, None)
}

#[allow(clippy::too_many_arguments)]
fn view_as<R: Reader>(
    schema: &Schema,
    r: &R,
    view: &View,
    params: &[Value],
    user: Option<u64>,
    operator: bool,
    cursor: Option<&str>,
    limit: Option<u64>,
    now: i64,
    spent: Option<&Cell<u64>>,
) -> Result<ViewResult, ExecError> {
    let mut ex = Exec::new(schema, r, params, user, now).as_operator(operator);
    if let Some(spent) = spent {
        ex = ex.sharing(spent);
    }
    let mut s = Slots::new(view.nslots);
    // La règle d'abord : un refus ne révèle rien des conditions d'entrée.
    check_rule(
        &ex,
        &view.policy,
        view.not_found,
        view.not_found_unless.as_ref(),
        &mut s,
    )?;
    view_admitted(&ex, &mut s, view, cursor, limit)
}

/// Un appel parmi ceux d'un `or` de vues : la vue, ses arguments, son
/// curseur et la taille de page demandée.
#[derive(Clone, Copy, Debug)]
pub struct ViewCall<'a> {
    pub view: &'a View,
    pub params: &'a [Value],
    pub cursor: Option<&'a str>,
    pub limit: Option<u64>,
}

/// `expose view a or b` et `load x = a(...) or b(...)` : les vues sont
/// essayées dans l'ordre ; la première dont la règle admet l'appelant répond,
/// et ses `check`, ses erreurs et son résultat sont définitifs. Si toutes
/// refusent, l'erreur est celle du dernier refus. Rend aussi le rang de la
/// vue qui a répondu (ou refusé en dernier). Les lectures des règles et de
/// la vue retenue partagent le budget `spent`.
pub fn run_view_first<R: Reader>(
    schema: &Schema,
    r: &R,
    calls: &[ViewCall<'_>],
    caller: Caller,
    now: i64,
    spent: &Cell<u64>,
) -> (usize, Result<ViewResult, ExecError>) {
    first_admitted(calls.len(), |i, admitted| {
        run_view_noting(schema, r, &calls[i], caller, now, spent, admitted)
    })
}

/// L'ordre d'un `or` de `n` vues : `run` exécute la vue de rang `i` et note
/// si sa règle a admis l'appelant. Un résultat vaut admission, même repris
/// d'une lecture précédente (#46).
pub fn first_admitted(
    n: usize,
    mut run: impl FnMut(usize, &Cell<bool>) -> Result<ViewResult, ExecError>,
) -> (usize, Result<ViewResult, ExecError>) {
    let mut last = (0, Err(ExecError::Forbidden));
    for i in 0..n {
        let admitted = Cell::new(false);
        match run(i, &admitted) {
            // La règle refuse : la vue suivante est essayée.
            Err(e @ (ExecError::Unauthenticated | ExecError::Forbidden | ExecError::NotFound)) if !admitted.get() => {
                last = (i, Err(e))
            }
            // Résultat, erreur de la vue, ou règle qui n'a pas pu être jugée
            // (budget, calcul) : définitif.
            res => return (i, res),
        }
    }
    last
}

/// Une vue parmi celles d'un `or`, comme `run_view_first` en exécute une ;
/// `admitted` devient vrai si sa règle admet l'appelant : un refus sans lui
/// fait essayer la vue suivante, une erreur avec lui est définitive.
pub fn run_view_noting<R: Reader>(
    schema: &Schema,
    r: &R,
    call: &ViewCall<'_>,
    caller: Caller,
    now: i64,
    spent: &Cell<u64>,
    admitted: &Cell<bool>,
) -> Result<ViewResult, ExecError> {
    let (user, operator) = match caller {
        Caller::User(u) => (u, false),
        Caller::Operator => (None, true),
    };
    let ex = Exec::new(schema, r, call.params, user, now)
        .as_operator(operator)
        .sharing(spent);
    let mut s = Slots::new(call.view.nslots);
    check_rule(
        &ex,
        &call.view.policy,
        call.view.not_found,
        call.view.not_found_unless.as_ref(),
        &mut s,
    )?;
    admitted.set(true);
    view_admitted(&ex, &mut s, call.view, call.cursor, call.limit)
}

/// `download ... from a(...) or b(...)` : la règle de la vue admet-elle
/// l'appelant ? Un refus (401, 403, 404) fait essayer la vue suivante ;
/// une règle qui n'a pas pu être jugée est une erreur définitive.
pub fn view_admits<R: Reader>(
    schema: &Schema,
    r: &R,
    view: &View,
    params: &[Value],
    user: Option<u64>,
    now: i64,
) -> Result<bool, ExecError> {
    let ex = Exec::new(schema, r, params, user, now);
    let mut s = Slots::new(view.nslots);
    match check_rule(
        &ex,
        &view.policy,
        view.not_found,
        view.not_found_unless.as_ref(),
        &mut s,
    ) {
        Ok(()) => Ok(true),
        Err(ExecError::Unauthenticated | ExecError::Forbidden | ExecError::NotFound) => Ok(false),
        Err(e) => Err(e),
    }
}

/// La suite d'une vue dont la règle a admis l'appelant : conditions
/// d'entrée, curseur, requête.
fn view_admitted<R: Reader>(
    ex: &Exec<'_, R>,
    s: &mut Slots,
    view: &View,
    cursor: Option<&str>,
    limit: Option<u64>,
) -> Result<ViewResult, ExecError> {
    // Filtre facultatif donné : la variante servie par son index (28
    // décembre 2026). Même règle, mêmes `check`, mêmes lignes.
    let view = view.for_params(ex.params);
    for k in &view.checks {
        if !matches!(ex.eval(&k.cond, s)?, Value::Bool(true)) {
            return Err(ExecError::Failed(k.code.clone()));
        }
    }
    let page = match limit {
        None => view.query.page,
        Some(l) if view.page_max().is_some_and(|m| (1..=m).contains(&l)) => Some(l),
        Some(_) => return Err(ExecError::Failed("invalid_param".into())),
    };
    // Issue #4 : la page N saute (N − 1) pages ; N hors de 1..=k, ou N > 1
    // avec un curseur, est un paramètre invalide.
    if let (Some(nb), Some(size)) = (view.query.numbered, page) {
        let n = match ex.eval(&CExpr::Param(nb.param), s)? {
            Value::Int(n) if (1..=nb.max as i64).contains(&n) => n as u64,
            // 26 décembre 2026 (Atlas, F2-16) : au-delà de k, la page est
            // vide si la liste finit avant la page k + 1, ce que dit une
            // lecture d'une ligne après les k pages (le coût de la page k).
            // Sinon le numéro reste refusé.
            Value::Int(n) if n > nb.max as i64 && cursor.is_none() => {
                ex.skip.set(nb.max.saturating_mul(size));
                let past = view_page(ex, s, view, None, Some(1));
                ex.skip.set(0);
                return match past {
                    Ok(r) if r.rows.is_empty() => Ok(ViewResult {
                        rows: Vec::new(),
                        next_cursor: None,
                        prev_cursor: None,
                        rows_read: r.rows_read,
                    }),
                    _ => Err(ExecError::Failed("invalid_param".into())),
                };
            }
            _ => return Err(ExecError::Failed("invalid_param".into())),
        };
        if n > 1 && cursor.is_some() {
            return Err(ExecError::Failed("invalid_param".into()));
        }
        ex.skip.set((n - 1).saturating_mul(size));
    }
    let out = view_page(ex, s, view, cursor, page);
    ex.skip.set(0);
    out
}

/// Un paquet d'un export CSV (`download ... as csv`) : la vue entière,
/// règle et `check` compris, pour `size` lignes au plus à partir de
/// `cursor`, quelle que soit sa taille de page déclarée. Une vue à `limit`
/// rend ses lignes en un seul paquet, sans curseur suivant.
#[allow(clippy::too_many_arguments)]
pub fn run_view_export<R: Reader>(
    schema: &Schema,
    r: &R,
    view: &View,
    params: &[Value],
    user: Option<u64>,
    cursor: Option<&str>,
    size: u64,
    now: i64,
) -> Result<ViewResult, ExecError> {
    let ex = Exec::new(schema, r, params, user, now);
    let view = view.for_params(params);
    let mut s = Slots::new(view.nslots);
    check_rule(
        &ex,
        &view.policy,
        view.not_found,
        view.not_found_unless.as_ref(),
        &mut s,
    )?;
    for k in &view.checks {
        if !matches!(ex.eval(&k.cond, &mut s)?, Value::Bool(true)) {
            return Err(ExecError::Failed(k.code.clone()));
        }
    }
    let page = view.paged().then_some(size.max(1));
    view_page(&ex, &mut s, view, cursor, page)
}

/// La requête d'une vue admise, pour une taille de page donnée.
fn view_page<R: Reader>(
    ex: &Exec<'_, R>,
    s: &mut Slots,
    view: &View,
    cursor: Option<&str>,
    page: Option<u64>,
) -> Result<ViewResult, ExecError> {
    // Un curseur de page précédente arrive précédé de `BEFORE` (le serveur
    // l'a ouvert, signé pour une lecture à rebours).
    let (cursor, backward) = match cursor.map(|c| (c.strip_prefix(BEFORE), c)) {
        Some((Some(c), _)) => (Some(c), true),
        Some((None, c)) => (Some(c), false),
        None => (None, false),
    };
    let cursor = match cursor {
        Some(c) if view.paged() => Some(
            crate::auth::b64_decode_max(c, crate::auth::CURSOR_MAX)
                .filter(|k| !k.is_empty())
                .ok_or(ExecError::BadCursor)?,
        ),
        Some(_) => return Err(ExecError::BadCursor),
        None => None,
    };
    let rows = match (&cursor, backward, page) {
        (Some(c), true, Some(p)) => ex.query_before(&view.query, s, c, p)?,
        (_, true, _) => return Err(ExecError::BadCursor),
        _ => ex.query_sized(&view.query, s, cursor.as_deref(), page)?,
    };
    if view.returns_one && rows.rows.is_empty() {
        return Err(ExecError::NotFound);
    }
    Ok(ViewResult {
        rows: rows.rows,
        next_cursor: rows.next_cursor.map(|k| crate::auth::b64_encode(&k)),
        prev_cursor: rows.prev_cursor.map(|k| crate::auth::b64_encode(&k)),
        rows_read: ex.rows_read.get(),
    })
}

/// `replace`, `substring`, `split_part`, `strpos` (27 décembre 2026),
/// comptés en caractères comme dans PostgreSQL ; un argument `null` rend
/// `null`.
fn text_fn(f: lingot_check::ir::TextFn, vals: &[Value]) -> Value {
    use lingot_check::ir::TextFn;
    let text = |i: usize| match vals.get(i) {
        Some(Value::Text(t)) => Some(&**t),
        _ => None,
    };
    let int = |i: usize| match vals.get(i) {
        Some(Value::Int(n)) => Some(*n),
        _ => None,
    };
    if vals.iter().any(Value::is_null) {
        return Value::Null;
    }
    match f {
        TextFn::Replace => match (text(0), text(1), text(2)) {
            (Some(t), Some(""), Some(_)) => Value::text(t),
            (Some(t), Some(a), Some(b)) => Value::text(&t.replace(a, b)),
            _ => Value::Null,
        },
        TextFn::Substring => {
            let (Some(t), Some(start)) = (text(0), int(1)) else {
                return Value::Null;
            };
            // Fenêtre [start, start + n) en rangs de caractères (1 pour le
            // premier), coupée à [1, longueur].
            let end = match int(2) {
                Some(n) if n < 0 => return Value::text(""),
                Some(n) => start.saturating_add(n),
                None => i64::MAX,
            };
            let lo = start.max(1);
            if end <= lo {
                return Value::text("");
            }
            let skip = usize::try_from(lo - 1).unwrap_or(usize::MAX);
            let take = usize::try_from(end - lo).unwrap_or(usize::MAX);
            Value::text(&t.chars().skip(skip).take(take).collect::<String>())
        }
        TextFn::SplitPart => {
            let (Some(t), Some(sep), Some(n)) = (text(0), text(1), int(2)) else {
                return Value::Null;
            };
            if sep.is_empty() {
                return Value::text(if n == 1 || n == -1 { t } else { "" });
            }
            let parts: Vec<&str> = t.split(sep).collect();
            let at = if n > 0 {
                usize::try_from(n - 1).ok()
            } else if n < 0 {
                usize::try_from(n.unsigned_abs())
                    .ok()
                    .and_then(|k| parts.len().checked_sub(k))
            } else {
                None
            };
            Value::text(at.and_then(|i| parts.get(i)).copied().unwrap_or(""))
        }
        TextFn::Strpos => match (text(0), text(1)) {
            (Some(t), Some(p)) => Value::Int(t.find(p).map_or(0, |b| t[..b].chars().count() as i64 + 1)),
            _ => Value::Null,
        },
    }
}

/// Remplit un intervalle de page fusionnée par les clés présélectionnées
/// (triées, toutes tables confondues) qui tombent dans son intervalle, à
/// partir de sa position (curseur ou bord), dans le sens de lecture. Mêmes
/// bornes que `merge_fill` ; l'intervalle est alors entièrement lu.
fn merge_picked(idx: &IndexDef, run: &mut MergeRun, keys: &[(Vec<u8>, [u8; 8])], back: bool) {
    run.done = true;
    let Some((pos, excl)) = run.pos.take() else {
        return;
    };
    let lo = keys.partition_point(|(k, _)| k.as_slice() < run.start.as_slice());
    let hi = match &run.end {
        Some(e) => keys.partition_point(|(k, _)| k.as_slice() < e.as_slice()),
        None => keys.len(),
    };
    let slice = &keys[lo..hi.max(lo)];
    let entry = |(k, id): &(Vec<u8>, [u8; 8])| (k.clone(), if idx.unique { id.to_vec() } else { Vec::new() });
    if back {
        let n = slice.partition_point(|(k, _)| {
            if excl {
                k.as_slice() < pos.as_slice()
            } else {
                k.as_slice() <= pos.as_slice()
            }
        });
        run.buf.extend(slice[..n].iter().rev().map(entry));
    } else {
        let n = slice.partition_point(|(k, _)| {
            if excl {
                k.as_slice() <= pos.as_slice()
            } else {
                k.as_slice() < pos.as_slice()
            }
        });
        run.buf.extend(slice[n..].iter().map(entry));
    }
}

#[cfg(test)]
mod text_fn_tests {
    use super::text_fn;
    use lingot_check::ir::TextFn;
    use lingot_store::Value;

    fn t(s: &str) -> Value {
        Value::text(s)
    }

    #[test]
    fn they_follow_postgresql_in_characters() {
        let cases: Vec<(TextFn, Vec<Value>, Value)> = vec![
            (TextFn::Replace, vec![t("a-b-c"), t("-"), t("+")], t("a+b+c")),
            (TextFn::Replace, vec![t("abc"), t(""), t("x")], t("abc")),
            (TextFn::Replace, vec![t("été"), t("é"), t("e")], t("ete")),
            (
                TextFn::Substring,
                vec![t("héllo"), Value::Int(2), Value::Int(3)],
                t("éll"),
            ),
            (TextFn::Substring, vec![t("héllo"), Value::Int(2)], t("éllo")),
            (TextFn::Substring, vec![t("abc"), Value::Int(0), Value::Int(2)], t("a")),
            (TextFn::Substring, vec![t("abc"), Value::Int(-5), Value::Int(2)], t("")),
            (TextFn::Substring, vec![t("abc"), Value::Int(9)], t("")),
            (TextFn::Substring, vec![t("abc"), Value::Int(1), Value::Int(-1)], t("")),
            (TextFn::SplitPart, vec![t("a,b,c"), t(","), Value::Int(2)], t("b")),
            (TextFn::SplitPart, vec![t("a,b,c"), t(","), Value::Int(-1)], t("c")),
            (TextFn::SplitPart, vec![t("a,b,c"), t(","), Value::Int(4)], t("")),
            (TextFn::SplitPart, vec![t("a,b,c"), t(","), Value::Int(-4)], t("")),
            (TextFn::SplitPart, vec![t("a,b,c"), t(","), Value::Int(0)], t("")),
            (TextFn::SplitPart, vec![t("abc"), t(""), Value::Int(1)], t("abc")),
            (
                TextFn::SplitPart,
                vec![t("x@ex.org"), t("@"), Value::Int(2)],
                t("ex.org"),
            ),
            (TextFn::Strpos, vec![t("héllo"), t("llo")], Value::Int(3)),
            (TextFn::Strpos, vec![t("abc"), t("z")], Value::Int(0)),
            (TextFn::Strpos, vec![t("abc"), t("")], Value::Int(1)),
            (TextFn::Replace, vec![Value::Null, t("a"), t("b")], Value::Null),
            (TextFn::SplitPart, vec![t("a"), t(","), Value::Null], Value::Null),
        ];
        for (f, args, want) in cases {
            assert_eq!(text_fn(f, &args), want, "{f:?}({args:?})");
        }
    }
}

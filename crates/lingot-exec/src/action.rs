//! Exécution des actions : une transaction, tout ou rien.

use crate::eval::{Exec, ExecError, Slots};
use lingot_check::ir::*;
use lingot_store::rows::{check_row, conflict_id, id_key};
use lingot_store::schema::{TREE_JOURNAL, TREE_META};
use lingot_store::value::{day_of, write_text};
use lingot_store::{Reader, WriteError, WriteTx, delete_row, insert_row, update_row};
use std::collections::HashSet;

pub(crate) fn write_error(e: WriteError) -> ExecError {
    match e {
        WriteError::Unique(..) => ExecError::Failed("unique_violation".into()),
        WriteError::ForeignKey(..) => ExecError::Failed("foreign_key_violation".into()),
        WriteError::NotNull(..) | WriteError::BadId(..) => ExecError::Failed("invalid_param".into()),
        WriteError::TooCostly => ExecError::Failed("too_costly".into()),
        // Rapport n° 63, m5 : la borne passée se lit au journal du serveur.
        // 13 décembre 2026 : pour un `text`, la ligne nomme la limite, la
        // déclaration qui la relève, son plafond et la voie `file`.
        // Rapport n° 67 (m3) : la phrase suit l'erreur jusqu'à la réponse
        // du mode `dev`.
        WriteError::TooLarge(column, got, max, raisable) => {
            let why = too_large(&column, got, max, raisable);
            eprintln!("{why}");
            ExecError::Bound("too_costly", why)
        }
        WriteError::Quota => ExecError::Failed("quota_exceeded".into()),
        WriteError::Store(e) => ExecError::Store(e),
    }
}

/// La ligne du journal du serveur pour une valeur qu'une colonne ne garde
/// pas (`too_costly`).
pub fn too_large(column: &str, got: usize, max: usize, raisable: bool) -> String {
    let limit = lingot_store::rows::TEXT_LIMIT_BYTES;
    let name = column.rsplit('.').next().unwrap_or(column);
    if !raisable {
        format!(
            "lingot: too_costly: a value of {got} bytes does not fit the column `{column}`, which keeps {max} bytes at most: store less, or keep the content as a `file`"
        )
    } else if got > limit {
        format!(
            "lingot: too_costly: a value of {got} bytes does not fit the column `{column}`, which keeps {max} bytes at most, and a `text` column never keeps more than {limit} (`max_bytes`): keep the content as a `file`, or store less"
        )
    } else {
        format!(
            "lingot: too_costly: a value of {got} bytes does not fit the column `{column}`, which keeps {max} bytes at most: raise the limit of the column in the schema, `{name} text max_bytes {}` (at most {limit}), or store less, or keep the content as a `file`",
            got.next_power_of_two().clamp(max + 1, limit)
        )
    }
}

/// Ce que le serveur a préparé hors du fil d'écriture pour les appels
/// `auth_*` d'une action : un hachage coûte des dizaines de millisecondes et
/// ne se calcule jamais dans la transaction.
#[derive(Clone, Debug, Default)]
pub struct AuthInput {
    /// `auth_signup` : adresse contrôlée, en minuscules, et hachage du mot de
    /// passe.
    pub signup: Option<(String, String)>,
    /// `auth_login` : le compte, et le hachage contre lequel le mot de passe
    /// a été vérifié.
    pub login: Option<(u64, String)>,
    /// `auth_login` : le hachage au coût nominal du mot de passe vérifié,
    /// quand celui du compte est d'un coût moindre (import à coût réduit).
    /// La transaction qui ouvre la session le range.
    pub rehash: Option<String>,
    /// `auth_set_password` : hachage du nouveau mot de passe.
    pub new_hash: Option<String>,
    /// Appels d'extension faits avant la transaction (`ext::prepare`) : un
    /// module lent ne retient pas le fil d'écriture.
    pub ext: crate::ext::Prepared,
    /// Reçoit le carburant des appels d'extension faits dans la
    /// transaction (le budget restant si l'un échoue) : le serveur le
    /// compte à l'appelant (rapport n° 61, M1).
    pub ext_spent: Option<std::sync::Arc<std::sync::atomic::AtomicU64>>,
    /// `session.visitor` de l'appelant (issue #5), posé pour tout le corps
    /// de l'action sur le fil d'écriture.
    pub visitor: Option<std::sync::Arc<str>>,
}

/// Résultat d'une action réussie.
#[derive(Debug, Default, PartialEq)]
pub struct Done {
    /// Valeurs de `return`.
    pub values: Vec<Value>,
    /// Compte dont le serveur ouvre la session (`auth_signup`, `auth_login`).
    pub session_for: Option<u64>,
    /// Comptes dont toutes les sessions ont été fermées
    /// (`auth_set_password`) : le serveur prévient leurs pages en direct
    /// après la validation.
    pub signed_out: Vec<u64>,
    /// Travaux inscrits par `perform` : le serveur réveille leur livraison
    /// après la validation.
    pub performed: usize,
    /// Travaux inscrits par des instructions `in batches` : le serveur les
    /// exécute après la validation.
    pub batched: usize,
}

/// Valeur d'une colonne d'un `insert` : expression, défaut dynamique, ou
/// colonne `row[i]` du `select`.
fn insert_value(
    v: &InsertValue,
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    row: &[Value],
    at: (usize, usize),
) -> Result<Value, ExecError> {
    Ok(match v {
        InsertValue::Expr(e) => ex.eval_into(at.0, at.1, e, s)?,
        InsertValue::Now => Value::Ts(ex.now.div_euclid(1_000_000) * 1_000_000),
        InsertValue::Today => Value::Date(day_of(ex.now)),
        InsertValue::SessionUser => ex.user.map_or(Value::Null, Value::Id),
        // Issue #35 : sans navigateur (API, `schedule`), une colonne `not
        // null` du navigateur ne se remplit pas ; le code le dit.
        InsertValue::SessionVisitor => match crate::eval::session_visitor() {
            Value::Null if ex.schema.tables[at.0].cols[at.1].not_null => {
                return Err(ExecError::Failed("no_browser".into()));
            }
            v => v,
        },
        InsertValue::FromSelect(i) => row[*i].clone(),
    })
}

/// Insère les lignes lues par le `select` d'un `insert`. Rend le nombre de
/// lignes créées (une ligne ignorée par `on conflict do nothing` ne compte
/// pas) ou mises à jour (`on conflict ... do update`).
pub(crate) fn insert_rows(
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    table: usize,
    defaults: &[InsertValue],
    rows: Vec<Vec<Value>>,
    on_conflict_nothing: bool,
    upsert: Option<&Upsert>,
) -> Result<u64, ExecError> {
    let mut created = 0;
    let mut seen = HashSet::new();
    for row in rows {
        let mut vals = Vec::with_capacity(defaults.len());
        for (c, v) in defaults.iter().enumerate() {
            vals.push(insert_value(v, ex, s, &row, (table, c))?);
        }
        if let Some(up) = upsert {
            created += u64::from(upsert_row(ex, s, table, up, &mut vals, &mut seen)?);
            continue;
        }
        let id = insert_row(ex.r, ex.schema, table, &mut vals, on_conflict_nothing).map_err(write_error)?;
        created += u64::from(id.is_some());
    }
    Ok(created)
}

/// `on conflict (k) do update` : insère la ligne proposée `vals`, ou met à
/// jour la ligne qui porte déjà sa clé `unique` (une lecture, comptée dans
/// le budget). La ligne proposée est contrôlée comme une insertion
/// (`not null`, clés étrangères) ; la mise à jour comme un `update` (index,
/// autres contraintes `unique`, clés étrangères modifiées). `seen` : lignes
/// que l'instruction a déjà créées ou mises à jour ; en toucher une seconde
/// fois (deux éléments d'un flux de même clé) est une `unique_violation`,
/// qui défait toute l'action. Rend vrai si une ligne a été écrite.
fn upsert_row(
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    table: usize,
    up: &Upsert,
    vals: &mut [Value],
    seen: &mut HashSet<u64>,
) -> Result<bool, ExecError> {
    ex.read_one()?;
    let Some(id) = conflict_id(ex.r, ex.schema, table, up.index, vals)? else {
        if let Some(id) = insert_row(ex.r, ex.schema, table, vals, false).map_err(write_error)? {
            seen.insert(id);
        }
        return Ok(true);
    };
    if !seen.insert(id) {
        return Err(ExecError::Failed("unique_violation".into()));
    }
    check_row(ex.r, ex.schema, table, vals).map_err(write_error)?;
    let t = &ex.schema.tables[table];
    let mut buf = Vec::new();
    if !ex.r.get(t.tree, &id_key(id), &mut buf)? {
        return Err(ExecError::Store(lingot_store::StoreError(format!(
            "unique index of `{}` names a missing row",
            t.name
        ))));
    }
    let old = t.layout.decode(&buf, id);
    s.bind(up.cur, table, id, &buf);
    let mut proposed = Vec::new();
    t.layout.encode(vals, &mut proposed);
    s.bind(up.excluded, table, 0, &proposed);
    if let Some(cond) = &up.cond
        && !matches!(ex.eval(cond, s)?, Value::Bool(true))
    {
        return Ok(false);
    }
    let mut new = old.clone();
    for (c, e) in &up.sets {
        new[*c] = ex.eval_into(table, *c, e, s)?;
    }
    update_row(ex.r, ex.schema, table, id, &old, &new).map_err(write_error)?;
    Ok(true)
}

/// Applique les `set` d'un `update` aux lignes `ids`, liées à `slot`. Rend
/// le nombre de lignes qui existaient encore.
pub(crate) fn update_ids(
    ex: &Exec<'_, WriteTx>,
    s: &mut Slots,
    table: usize,
    slot: usize,
    sets: &[(usize, CExpr)],
    ids: Vec<u64>,
) -> Result<u64, ExecError> {
    let t = &ex.schema.tables[table];
    let mut buf = Vec::new();
    let mut touched = 0;
    for id in ids {
        if !ex.r.get(t.tree, &id_key(id), &mut buf)? {
            continue;
        }
        touched += 1;
        let old = t.layout.decode(&buf, id);
        s.bind(slot, table, id, &buf);
        let mut new = old.clone();
        for (c, e) in sets {
            new[*c] = ex.eval_into(table, *c, e, s)?;
        }
        update_row(ex.r, ex.schema, table, id, &old, &new).map_err(write_error)?;
    }
    Ok(touched)
}

/// Supprime les lignes `ids`. Lignes de cette table seulement : les
/// suppressions en cascade ne comptent pas.
pub(crate) fn delete_ids(ex: &Exec<'_, WriteTx>, table: usize, ids: Vec<u64>) -> Result<u64, ExecError> {
    let mut touched = 0;
    for id in ids {
        touched += u64::from(delete_row(ex.r, ex.schema, table, id).map_err(write_error)?);
    }
    Ok(touched)
}

/// Une instruction d'écriture exécutée en entier : toutes ses lignes lues,
/// puis écrites. Rend le nombre de lignes écrites ; `None` pour une
/// instruction qui n'est ni un `insert ... select`, ni un `update`, ni un
/// `delete`.
pub(crate) fn write_whole(ex: &Exec<'_, WriteTx>, s: &mut Slots, stmt: &CStmt) -> Result<Option<u64>, ExecError> {
    Ok(Some(match stmt {
        CStmt::InsertSelect {
            table,
            defaults,
            query,
            on_conflict_nothing,
            upsert,
            ..
        } => {
            let rows = ex.query_sized(query, s, None, None)?.rows;
            insert_rows(ex, s, *table, defaults, rows, *on_conflict_nothing, upsert.as_deref())?
        }
        CStmt::Update { table, query, sets, .. } => {
            let slot = query.steps[0].slot;
            let mut ids = Vec::new();
            ex.for_each(query, s, &mut |s| {
                ids.push(s.id(slot));
                true
            })?;
            update_ids(ex, s, *table, slot, sets, ids)?
        }
        CStmt::Delete { table, query, .. } => {
            let slot = query.steps[0].slot;
            let mut ids = Vec::new();
            ex.for_each(query, s, &mut |s| {
                ids.push(s.id(slot));
                true
            })?;
            delete_ids(ex, *table, ids)?
        }
        _ => return Ok(None),
    }))
}

/// Une valeur `redirect` admise : un chemin local (`/...`, ni `//` ni `/\`),
/// en ASCII imprimable sans espace ni barre oblique inverse, de
/// `REDIRECT_MAX_BYTES` octets au plus. Rien d'autre ne part dans `Location`.
pub fn valid_redirect(path: &str) -> bool {
    path.starts_with('/')
        && !path.starts_with("//")
        && path.len() <= REDIRECT_MAX_BYTES
        && path.bytes().all(|b| (0x21..0x7f).contains(&b) && b != b'\\')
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
    action_as(
        schema,
        w,
        action,
        params,
        user,
        user,
        false,
        false,
        now,
        now,
        &AuthInput::default(),
    )
    .map(|d| d.values)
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
    action_as(
        schema,
        w,
        action,
        params,
        None,
        None,
        true,
        false,
        now,
        real_now,
        &AuthInput::default(),
    )
    .map(|d| d.values)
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
    action_as(
        schema,
        w,
        action,
        params,
        user,
        user,
        false,
        false,
        now,
        real_now,
        &AuthInput::default(),
    )
    .map(|d| d.values)
}

/// L'exécution complète, celle du serveur : `operator` si l'appelant a
/// vérifié le secret, `auth` pour les appels `auth_*` de l'action. Rend aussi
/// le compte dont la session est à ouvrir.
#[allow(clippy::too_many_arguments)]
pub fn run_action_with(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: Vec<Value>,
    user: Option<u64>,
    operator: bool,
    now: i64,
    real_now: i64,
    auth: &AuthInput,
) -> Result<Done, ExecError> {
    action_as(
        schema,
        w,
        action,
        params,
        if operator { None } else { user },
        if operator { None } else { user },
        operator,
        false,
        now,
        real_now,
        auth,
    )
}

/// Exécute l'action `then` ou `else` d'un effet : pour l'opérateur, sans
/// utilisateur (`session.user_id` vaut `null`), comme une action planifiée.
/// `account` : le compte de l'action qui a fait `perform`, `None` si elle
/// n'en avait pas. Les travaux par lots et les appels sortants que cette
/// suite inscrit lui sont rattachés : plafond par compte, tour de rôle,
/// clôture par l'opérateur. Rien de ce que la source lit n'en dépend.
pub fn run_followup(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: Vec<Value>,
    account: Option<u64>,
    now: i64,
    real_now: i64,
) -> Result<Done, ExecError> {
    action_as(
        schema,
        w,
        action,
        params,
        None,
        account,
        true,
        true,
        now,
        real_now,
        &AuthInput::default(),
    )
}

/// `user` : ce que vaut `session.user_id`. `account` : le compte auquel
/// sont rattachés les travaux que l'action inscrit ; le même, sauf pour la
/// suite d'un effet (voir `run_followup`). `foreign` : la suite d'un effet,
/// dont les paramètres viennent d'un tiers ; le budget d'octets JSON vaut
/// alors même pour l'opérateur (rapport n° 33, M2).
#[allow(clippy::too_many_arguments)]
fn action_as(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    mut params: Vec<Value>,
    user: Option<u64>,
    account: Option<u64>,
    operator: bool,
    foreign: bool,
    now: i64,
    real_now: i64,
    auth: &AuthInput,
) -> Result<Done, ExecError> {
    let mark = w.mark();
    params.resize(action.params.len() + action.nlets, Value::Null);
    w.set_author(Some(author_of(user, &action.name, now)));
    let ran = run_body(
        schema,
        w,
        action,
        &mut params,
        user,
        account,
        operator,
        foreign,
        now,
        auth,
    );
    w.set_author(None);
    match ran {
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

/// L'auteur que l'historique (`with history`) garde pour les écritures
/// d'une exécution : `session.user_id` (`None` sans utilisateur), l'action,
/// et l'instant de la source à la seconde, celui de `now()`.
pub(crate) fn author_of(user: Option<u64>, action: &str, now: i64) -> lingot_store::Author {
    lingot_store::Author {
        user,
        action: action.into(),
        at: now.div_euclid(1_000_000) * 1_000_000,
    }
}

/// Un appel `auth_*` sans ce que le serveur devait préparer : l'action a été
/// lancée par une voie qui ne hache pas (jamais dans le fil d'écriture).
fn unprepared(call: &str) -> ExecError {
    ExecError::Store(lingot_store::StoreError(format!(
        "`{call}` needs a password prepared outside the write transaction"
    )))
}

#[allow(clippy::too_many_arguments)]
fn run_body(
    schema: &Schema,
    w: &WriteTx,
    action: &Action,
    params: &mut [Value],
    user: Option<u64>,
    account: Option<u64>,
    operator: bool,
    foreign: bool,
    now: i64,
    auth: &AuthInput,
) -> Result<Done, ExecError> {
    // Issue #11 : un drapeau d'absence que l'appelant n'a pas rempli vaut
    // faux (le paramètre est tenu pour envoyé : planification, suite d'un
    // effet, appel d'une autre action).
    for k in 0..action.absent.len() {
        if let Some(v) = params.get_mut(action.params.len() + k)
            && v.is_null()
        {
            *v = Value::Bool(false);
        }
    }
    let mut s = Slots::new(action.nslots);
    let _visitor = crate::eval::enter_visitor(auth.visitor.clone());
    // Un seul budget de lecture pour la règle et toutes les instructions.
    let spent = std::cell::Cell::new(0u64);
    crate::eval::check_rule(
        &Exec::new(schema, w, params, user, now)
            .as_operator(operator)
            .foreign_json(foreign)
            .sharing(&spent),
        &action.policy,
        action.not_found,
        action.not_found_unless.as_ref(),
        &mut s,
    )?;
    let mut out = Vec::new();
    let mut session_for = None;
    let mut signed_out = Vec::new();
    let mut performed = 0usize;
    let mut batched = 0usize;
    // Exécution à laquelle appartiennent les travaux par lots de l'action :
    // l'identifiant du premier.
    let mut run = None;
    // Carburant des appels d'extension : [dans la transaction, `early`].
    let mut ext_fuel = [crate::ext::tx_fuel(action), crate::ext::early_fuel(action)];
    for (si, stmt) in action.stmts.iter().enumerate() {
        let ex = Exec::new(schema, w, params, user, now)
            .as_operator(operator)
            .foreign_json(foreign)
            .sharing(&spent)
            .writing();
        // `in batches` : le premier lot s'exécute ici, dans la transaction
        // et le budget de l'action ; une ligne refusée fait échouer l'action
        // comme toute écriture. S'il reste des lignes, un travail est inscrit
        // au curseur atteint. Dès qu'une instruction de cette exécution a
        // laissé un travail, les suivantes s'inscrivent entières : l'ordre
        // des instructions est gardé. Le travail vit dans la transaction :
        // une action défaite n'en laisse aucun.
        if let Some(batch) = stmt.batch() {
            // La borne de l'instruction : elle ne traite que les lignes de
            // sa table menante qui existent à cet instant. Une instruction
            // inscrite entière derrière une autre reçoit la sienne quand son
            // tour vient : elle voit ce que la précédente aura écrit.
            let bound = match run {
                None => crate::batches::lead_bound(w, schema, stmt)?,
                Some(_) => 0,
            };
            let first = match run {
                None => Some(crate::batches::first_batch(&ex, &mut s, stmt, bound)?),
                Some(_) => None,
            };
            let (rows, cursor, finished) = first.clone().unwrap_or_default();
            if !finished {
                let id = crate::batches::enqueue(
                    w,
                    schema,
                    action,
                    si,
                    batch,
                    params,
                    account,
                    operator,
                    now,
                    run,
                    crate::batches::Start {
                        cursor,
                        rows,
                        batches: u32::from(first.is_some()),
                        bound,
                    },
                )?;
                run.get_or_insert(id);
                batched += 1;
            }
            continue;
        }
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
                upsert,
                let_param,
                count_param,
            } => {
                let mut vals = Vec::with_capacity(values.len());
                for (c, v) in values.iter().enumerate() {
                    vals.push(insert_value(v, &ex, &mut s, &[], (*table, c))?);
                }
                let written = match upsert {
                    Some(up) => upsert_row(&ex, &mut s, *table, up, &mut vals, &mut HashSet::new())?,
                    None => insert_row(w, schema, *table, &mut vals, *on_conflict_nothing)
                        .map_err(write_error)?
                        .is_some(),
                };
                if let Some(pi) = count_param {
                    params[*pi] = Value::Int(i64::from(written));
                }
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
            CStmt::InsertSelect { count_param, .. } => {
                let written = write_whole(&ex, &mut s, stmt)?.unwrap_or(0);
                if let Some(pi) = count_param {
                    params[*pi] = Value::Int(written as i64);
                }
            }
            CStmt::Update { let_param, .. } | CStmt::Delete { let_param, .. } => {
                let touched = write_whole(&ex, &mut s, stmt)?.unwrap_or(0);
                if let Some(pi) = let_param {
                    params[*pi] = Value::Int(touched as i64);
                }
            }
            CStmt::Return { items } => {
                for (name, e, _) in items {
                    let v = ex.eval(e, &mut s)?;
                    // Contrôlée avant la validation : une valeur refusée
                    // défait toute l'action.
                    if name == "redirect"
                        && let Value::Text(t) = &v
                        && !valid_redirect(t)
                    {
                        return Err(ExecError::Failed("invalid_redirect".into()));
                    }
                    out.push(v);
                }
            }
            CStmt::Let { param, expr } => {
                let v = ex.eval(expr, &mut s)?;
                params[*param] = v;
            }
            CStmt::LetToken { param } => params[*param] = Value::text(&crate::auth::random_token()),
            CStmt::LetCode { param, digits } => params[*param] = Value::text(&crate::auth::random_code(*digits)),
            CStmt::LetExtern {
                param,
                func,
                args,
                early,
            } => {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(ex.eval(a, &mut s)?);
                }
                // Deux comptes de carburant par action : les appels `early`,
                // et ceux qui se font ici. Tenus de la même façon que l'appel
                // ait été préparé ou non : l'issue n'en dépend pas.
                let fuel = &mut ext_fuel[usize::from(*early)];
                let mut in_tx = false;
                let out = match auth.ext.get(si, &vals) {
                    // Fait avant la transaction, pour ces arguments-là.
                    Some(out) => out,
                    None => {
                        in_tx = true;
                        // Sur place, le fil d'écriture est retenu : jamais
                        // plus que le budget de la transaction par appel,
                        // même pour un appel `early` non préparé (action
                        // planifiée, suite d'un effet) d'une application
                        // qui a relevé `[extensions] fuel`.
                        let here = (*fuel).min(func.tx_fuel);
                        let out = crate::ext::call_with(func, &vals, here, Some(w.objects()));
                        if let Some(spent) = &auth.ext_spent {
                            let used = out.as_ref().map_or(here, |(_, used)| *used);
                            spent.fetch_add(used, std::sync::atomic::Ordering::Relaxed);
                        }
                        out
                    }
                };
                let (v, used) = out.map_err(|f| f.into_error(&action.name, func, in_tx))?;
                *fuel = fuel.saturating_sub(used);
                params[*param] = v;
            }
            CStmt::Signup { param } => {
                let (email, hash) = auth.signup.as_ref().ok_or_else(|| unprepared("auth_signup"))?;
                // `created_at` se lit depuis la source : horloge de la source.
                let id = crate::auth::create_user(w, schema, email, hash, now)?;
                params[*param] = Value::Id(id);
                session_for = Some(id);
            }
            CStmt::Login { param } => {
                let (id, checked) = auth.login.as_ref().ok_or_else(|| unprepared("auth_login"))?;
                // Le mot de passe a pu changer depuis la vérification.
                if crate::auth::password_hash(w, *id)?.as_deref() != Some(checked.as_str()) {
                    return Err(ExecError::Failed("invalid_credentials".into()));
                }
                if let Some(new) = &auth.rehash {
                    crate::auth::rehash(w, *id, checked, new)?;
                }
                params[*param] = Value::Id(*id);
                session_for = Some(*id);
            }
            CStmt::SetPassword { user: target } => {
                let hash = auth.new_hash.as_ref().ok_or_else(|| unprepared("auth_set_password"))?;
                match ex.eval(target, &mut s)? {
                    Value::Id(id) => {
                        crate::auth::set_password(w, schema, id, hash)?;
                        signed_out.push(id);
                    }
                    _ => return Err(ExecError::Failed("not_found".into())),
                }
            }
            CStmt::RevokeTokens { user: target, label } => {
                let label = match ex.eval(label, &mut s)? {
                    Value::Null => None,
                    Value::Text(t) => Some(t),
                    _ => return Err(ExecError::Failed("invalid_param".into())),
                };
                match ex.eval(target, &mut s)? {
                    Value::Id(id) => crate::auth::revoke_tokens_of(w, schema, id, label.as_deref())?,
                    _ => return Err(ExecError::Failed("not_found".into())),
                };
            }
            CStmt::Perform {
                name,
                names,
                types,
                args,
                ..
            } => {
                // Le travail vit dans la transaction : une action défaite
                // n'envoie rien.
                performed += 1;
                if performed > EFFECTS_PER_ACTION {
                    return Err(ExecError::Failed("too_many_effects".into()));
                }
                let enums = schema.enum_values();
                let mut stored = Vec::with_capacity(args.len());
                for (e, ty) in args.iter().zip(types) {
                    let v = ex.eval(e, &mut s)?;
                    stored.push(
                        crate::jobs::stored(&v, *ty, &enums)
                            .ok_or_else(|| ExecError::Failed("invalid_param".into()))?,
                    );
                }
                // Le travail garde le compte : les travaux par lots de sa
                // suite lui seront rattachés.
                crate::jobs::enqueue_for(w, name, names.clone(), stored, account, now)?;
            }
        }
    }
    Ok(Done {
        values: out,
        session_for,
        signed_out,
        performed,
        batched,
    })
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
    for (i, (p, v)) in action.params.iter().zip(params).enumerate() {
        line.push('\t');
        line.push_str(&p.name);
        line.push('=');
        if action.secrets.contains(&i) {
            // Un mot de passe n'entre jamais au journal.
            line.push_str("\\*");
        } else if v.is_null() {
            line.push_str("\\N");
        } else {
            let mut t = String::new();
            match v {
                // Le journal garde la taille et le nom, jamais le contenu.
                Value::File(f) => t = format!("file:{}:{}", f.size, f.name),
                _ => write_text(v, p.ty, &enums, &mut t),
            }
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

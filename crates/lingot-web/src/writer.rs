//! Fil d'écriture. redb n'a qu'un écrivain : toutes les écritures passent par
//! ce fil, qui regroupe celles en attente dans une transaction. Une seule
//! validation durable (`fsync`) sert tout le lot ; chaque écriture qui échoue
//! est défaite par son journal d'annulation sans toucher aux autres. La
//! réponse ne part qu'après la validation.

use crate::clock::Clock;
use lingot_check::ir::{Policy, Program, Value};
use lingot_exec::jobs::{self, State};
use lingot_exec::{AuthInput, ExecError, auth, effects, run_action_with};
use lingot_store::value::now_micros;
use lingot_store::{Store, StoreError, WriteTx};
use std::sync::Arc;
use std::sync::mpsc;
use tokio::sync::oneshot;

/// Un lot sur tant est validé avec `fsync`, même sans autre écriture : la
/// base ne rend les pages libérées qu'à une validation durable, et une panne
/// ne refait jamais plus que ces lots.
pub const BATCH_SYNC_EVERY: u32 = 16;

pub enum Write {
    Action {
        action: usize,
        params: Vec<Value>,
        user: Option<u64>,
        /// Le serveur a vérifié le secret de l'opérateur.
        operator: bool,
        /// Mots de passe hachés ou vérifiés avant d'entrer ici, pour les
        /// appels `auth_*` de l'action.
        auth: AuthInput,
        /// `expose action ... returns <vue>(...)` : la vue est lue dans la
        /// transaction de l'action, juste après elle (26 décembre 2026).
        then: Option<Then>,
    },
    /// Exécution automatique d'un travail planifié : ignorée tant que
    /// l'horloge est figée.
    Scheduled {
        action: usize,
    },
    /// Fige l'horloge de la source, ou la rend réelle. Passe par le fil
    /// d'écriture pour s'ordonner avec les travaux planifiés : une fois la
    /// réponse partie, plus aucun ne s'exécute.
    ClockSet {
        at: Option<i64>,
    },
    /// Crée le compte et ouvre la session.
    Signup {
        email: String,
        hash: String,
    },
    OpenSession {
        user: u64,
    },
    /// Ouvre la session d'un compte dont le hachage vérifié, `checked`,
    /// était d'un coût réduit (import, 15 décembre 2026) : `new`, le même mot
    /// de passe au coût nominal, le remplace.
    OpenSessionRehashed {
        user: u64,
        checked: String,
        new: String,
    },
    /// Connexion par un fournisseur d'identité, jeton d'identité vérifié :
    /// ouvre une session pour le compte lié à (`issuer`, `sub`). Sans
    /// compte lié, `email` (vérifié chez le fournisseur, inscription admise
    /// par la limite) crée le compte et sa liaison ; `None` : `oidc_no_account`.
    /// `old_session` (le cookie que portait le navigateur) est fermée : la
    /// session qui s'ouvre est toujours neuve.
    Oidc {
        issuer: String,
        sub: String,
        email: Option<String>,
        old_session: Option<String>,
    },
    CloseSession {
        token: String,
        /// Le compte de cette session, si l'appelant le connaît : ses pages
        /// en direct sont prévenues après la validation.
        user: Option<u64>,
    },
    CreateToken {
        user: u64,
        label: String,
    },
    /// Supprime les jetons d'API du compte : ceux de ce libellé, tous sans
    /// libellé.
    RevokeTokens {
        user: u64,
        label: Option<String>,
    },
    /// Suite d'un appel sortant, écrite par le livreur.
    Job(JobWrite),
    /// Un lot du travail par lots `id` (`in batches`). Toujours seul dans sa
    /// transaction : une écriture ordinaire n'attend jamais deux lots.
    Batch {
        id: u64,
    },
    /// Un lot par tour (un compte après l'autre, puis une exécution après
    /// l'autre) à partir de `turn`, tant que le total tient dans les bornes
    /// d'un lot. Seule dans sa transaction, comme `Batch`.
    Batches {
        turn: lingot_exec::batches::Turn,
    },
    /// L'opérateur clôt des travaux par lots en attente : le travail `id` et
    /// les suivants de son exécution, ou tous ceux d'un compte.
    CancelBatches(Cancel),
    /// N'écrit rien : une validation ordinaire, donc durable, qui rend
    /// durables les lots validés avant elle.
    Sync,
    /// Une tranche de la purge de l'historique `table` (`history(<t>)`,
    /// `with history keep <n> days`) : au plus `budget` entrées
    /// (`rows::PURGE_SLICE` pour le serveur) plus vieilles que la rétention,
    /// à l'horloge de la source. Seule dans sa transaction, comme un lot ;
    /// ignorée tant que l'horloge est figée.
    HistoryPurge {
        table: usize,
        budget: usize,
    },
}

/// Les travaux par lots que l'opérateur clôt.
pub enum Cancel {
    Job(u64),
    /// `None` : ceux des exécutions sans compte.
    User(Option<u64>),
}

/// Ce que le livreur écrit dans la file après une tentative.
pub enum JobWrite {
    /// Tentative manquée, il en reste : le travail attend `delay_micros`.
    Retry {
        id: u64,
        attempts: u32,
        status: u16,
        delay_micros: i64,
    },
    /// Fin du travail. `ok` : réponse 2xx, l'action `then` s'exécute ; sinon
    /// l'action `else`. Le travail et l'action partagent la transaction : il
    /// ne passe à `done` que si `then` a été validée.
    Settle {
        id: u64,
        /// L'effet dans le programme joint ; `None` : plus déclaré, ou ses
        /// paramètres ne se lisent plus (aucune action n'est lancée).
        effect: Option<usize>,
        /// Paramètres du travail, pour les arguments de l'action.
        values: Vec<Value>,
        attempts: u32,
        status: u16,
        body: String,
        /// `response.json` : le corps entier sous forme compacte, s'il est
        /// un document valide et que l'action le reçoit.
        json: Option<String>,
        ok: bool,
    },
    /// Entrée de l'échéancier sans travail lisible : retirée.
    Forget { id: u64, at: i64, effect: String },
    /// Supprime les travaux terminés depuis plus de sept jours, et balaie
    /// une tranche des sessions (`auth::sweep_sessions`).
    Purge,
}

/// La vue d'un `returns`, à lire sur la transaction de l'action qui vient
/// de s'exécuter. Avant le 26 décembre 2026, elle était lue dans une
/// nouvelle transaction après la validation : sous concurrence, la réponse
/// pouvait montrer l'écriture d'un autre appelant (deux modifications
/// simultanées rendaient le même numéro de version, suite cachée de Notes,
/// C2-01). Lue ici, elle montre exactement l'état que l'action laisse.
#[derive(Debug)]
pub struct Then {
    pub view: usize,
    pub args: Vec<lingot_check::ir::RetSrc>,
    /// Les paramètres de l'action, copiés avant elle.
    pub kept: Vec<Value>,
}

#[derive(Debug, Default)]
pub struct Written {
    /// La réponse de la vue d'un `returns` : ses lignes, ou son refus.
    /// Un refus n'annule pas l'action.
    pub view: Option<Result<lingot_exec::ViewResult, ExecError>>,
    /// Valeurs de `return`.
    pub values: Vec<Value>,
    /// Nouvelle session à poser en cookie.
    pub session: Option<String>,
    pub token: Option<String>,
    /// Travail planifié non exécuté : l'horloge est figée.
    pub skipped: bool,
    /// Tables dont l'écriture a touché une ligne, cascades et `set null`
    /// compris, dans l'ordre du schéma : relevées dans la transaction par le
    /// fil d'écriture (`rows::take_written`), pas déduites de l'action. Les
    /// pages en direct qui lisent l'une d'elles sont prévenues. Vide pour
    /// une action sans ligne touchée, une session ou un jeton.
    pub tables: Vec<usize>,
    /// Ce que toute page peut montrer a changé sans qu'une table soit
    /// écrite (l'heure de la source) : toutes les pages en direct sont
    /// prévenues.
    pub everything: bool,
    /// Comptes dont une session a été fermée (`auth_logout`,
    /// `auth_set_password`) : leurs pages en direct, et elles seules, sont
    /// prévenues ; elles relisent, et sont renvoyées à la connexion.
    pub signed_out: Vec<u64>,
    /// La file des appels sortants a bougé (travail inscrit, horloge
    /// changée) : le livreur est réveillé après la validation.
    pub wake: bool,
    /// L'action `then` ou `else` d'un travail a échoué avec ce code : le
    /// travail est `failed`.
    pub job_error: Option<String>,
    /// Des travaux par lots ont été inscrits : leur exécution est réveillée
    /// après la validation.
    pub batches: bool,
    /// Ce qu'a fait le lot d'un `Write::Batch`.
    pub batch: Option<lingot_exec::batches::Progress>,
    /// Ce qu'ont fait les lots d'un `Write::Batches`.
    pub group: Option<lingot_exec::batches::Group>,
    /// Travaux clos par un `Write::CancelBatches` ; `None` : le travail
    /// nommé n'existe pas.
    pub cancelled: Option<u64>,
    /// Ce qu'a fait une tranche de `Write::HistoryPurge`.
    pub purged: Option<lingot_store::rows::Purge>,
    /// Demandée par [`Writer::send_pinned`] : une lecture ouverte par le fil
    /// d'écriture juste après la validation, avant toute autre écriture.
    /// Elle voit la base telle que cette validation l'a laissée (rapport
    /// n° 54, M1).
    pub snapshot: Option<Snapshot>,
}

/// Lecture ouverte juste après une validation (`Written::snapshot`).
pub struct Snapshot(pub lingot_store::db::ReadTx);

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Snapshot")
    }
}

/// Ce qu'une validation a fait, toutes ses écritures réunies.
#[derive(Debug, Default)]
pub struct Commit {
    /// Tables écrites (`Written::tables`), triées, sans doublon.
    pub tables: Vec<usize>,
    /// `Written::everything` pour l'une des écritures.
    pub everything: bool,
    /// Comptes dont une session a été fermée (`Written::signed_out`),
    /// triés, sans doublon.
    pub signed_out: Vec<u64>,
    /// La file des appels sortants a bougé.
    pub wake: bool,
    /// Des travaux par lots ont été inscrits.
    pub batches: bool,
}

type Reply = oneshot::Sender<Result<Written, ExecError>>;

struct Job {
    program: Arc<Program>,
    write: Write,
    reply: Reply,
    /// La réponse emporte la lecture qui suit la validation.
    pin: bool,
    /// Échéance de la requête qui envoie l'écriture (issue #1, rapport
    /// n° 71, G1) : l'action la lit sur le fil d'écriture.
    deadline: Option<lingot_exec::CpuBudget>,
}

/// Ce que reçoit le fil d'écriture.
enum Msg {
    Job(Box<Job>),
    /// Arrêt du serveur : le fil répond puis se termine, sans ouvrir d'autre
    /// transaction. Les écritures reçues avant ce message sont faites ; celles
    /// qui le suivent ne le sont pas, et leur requête reçoit une erreur.
    Stop(oneshot::Sender<()>),
}

#[derive(Clone)]
pub struct Writer {
    tx: mpsc::Sender<Msg>,
    /// Compteurs de la supervision : transactions, écritures, durées.
    pub stats: Arc<crate::monitor::WriteStats>,
}

/// Taille maximale d'un lot.
const MAX_BATCH: usize = 512;

/// Lit la vue d'un `returns` sur la transaction de l'action, avec
/// l'identité de l'appelant. Une valeur rendue `null` pour un paramètre
/// obligatoire ne désigne aucune ligne.
fn read_then(
    program: &Program,
    w: &WriteTx,
    t: &Then,
    values: &[Value],
    user: Option<u64>,
    operator: bool,
    now: i64,
) -> Result<lingot_exec::ViewResult, ExecError> {
    use lingot_check::ir::RetSrc;
    let view = &program.views[t.view];
    let args: Vec<Value> = t
        .args
        .iter()
        .zip(&view.params)
        .map(|(a, def)| match a {
            RetSrc::Value(i) => values.get(*i).cloned().unwrap_or(Value::Null),
            RetSrc::Param(i) => t.kept.get(*i).cloned().unwrap_or(Value::Null),
            RetSrc::Default => def.default.clone(),
        })
        .collect();
    if args
        .iter()
        .zip(&view.params)
        .any(|(v, def)| v.is_null() && !def.nullable)
    {
        return Err(ExecError::NotFound);
    }
    let caller = if operator {
        lingot_exec::Caller::Operator
    } else {
        lingot_exec::Caller::User(user)
    };
    lingot_exec::run_view_sized(&program.schema, w, view, &args, caller, None, None, now)
}

fn apply(w: &WriteTx, program: &Program, clock: &Clock, write: Write) -> Result<Written, ExecError> {
    // `real` : sessions, jetons, journal. `now` : ce que voit la source.
    let real = now_micros();
    let now = clock.at(real);
    let schema = &program.schema;
    Ok(match write {
        Write::Action {
            action,
            params,
            user,
            operator,
            auth: prepared,
            then,
        } => {
            let a = &program.actions[action];
            let done = run_action_with(schema, w, a, params, user, operator, now, real, &prepared)?;
            let view = then.map(|t| read_then(program, w, &t, &done.values, user, operator, now));
            // `auth_signup` ou `auth_login` réussi : la session s'ouvre dans
            // la même transaction, et expire à l'heure réelle.
            let session = match done.session_for {
                Some(user) => Some(auth::create_session(w, user, real)?),
                None => None,
            };
            Written {
                view,
                values: done.values,
                session,
                signed_out: done.signed_out,
                wake: done.performed > 0,
                batches: done.batched > 0,
                ..Default::default()
            }
        }
        Write::Scheduled { action } => {
            let a = &program.actions[action];
            if clock.fixed().is_some() || a.policy != Policy::Operator {
                return Ok(Written {
                    skipped: true,
                    ..Default::default()
                });
            }
            // Rapport n° 84, m14 : une planification ne passe aucun
            // paramètre ; ceux qui sont déclarés `= absent` sont absents.
            let params = a
                .params
                .iter()
                .map(|p| p.default.clone())
                .chain(a.absent.iter().map(|_| Value::Bool(true)))
                .collect();
            let done = run_action_with(schema, w, a, params, None, true, now, real, &AuthInput::default())?;
            Written {
                values: done.values,
                wake: done.performed > 0,
                batches: done.batched > 0,
                ..Default::default()
            }
        }
        Write::ClockSet { at } => {
            clock.set(at);
            Written {
                // L'heure réelle est rendue à la seconde entière.
                values: vec![
                    Value::Ts(at.unwrap_or(real.div_euclid(1_000_000) * 1_000_000)),
                    Value::Bool(at.is_some()),
                ],
                // L'heure de la source change : ce qui en dépend aussi, dont
                // les instants de reprise des appels sortants.
                everything: true,
                wake: true,
                ..Default::default()
            }
        }
        Write::Signup { email, hash } => {
            // `auth_user.created_at` se lit depuis la source : horloge de la
            // source. La session, elle, expire à l'heure réelle.
            let user = auth::create_user(w, schema, &email, &hash, now)?;
            Written {
                session: Some(auth::create_session(w, user, real)?),
                ..Default::default()
            }
        }
        Write::OpenSession { user } => Written {
            session: Some(auth::create_session(w, user, real)?),
            ..Default::default()
        },
        Write::OpenSessionRehashed { user, checked, new } => {
            auth::rehash(w, user, &checked, &new)?;
            Written {
                session: Some(auth::create_session(w, user, real)?),
                ..Default::default()
            }
        }
        Write::Oidc {
            issuer,
            sub,
            email,
            old_session,
        } => {
            let user = match (auth::oidc_user(w, &issuer, &sub)?, email) {
                (Some(user), _) => user,
                // `auth_user.created_at` suit l'horloge de la source, comme
                // pour l'inscription par mot de passe.
                (None, Some(email)) => auth::create_oidc_user(w, schema, &issuer, &sub, &email, now)?,
                (None, None) => return Err(ExecError::Failed("oidc_no_account".into())),
            };
            let mut signed_out = Vec::new();
            if let Some(old) = old_session {
                if let Some(prev) = auth::session_user(w, &old, real)? {
                    signed_out.push(prev);
                }
                auth::delete_session(w, &old)?;
            }
            Written {
                session: Some(auth::create_session(w, user, real)?),
                signed_out,
                ..Default::default()
            }
        }
        Write::CloseSession { token, user } => {
            auth::delete_session(w, &token)?;
            Written {
                signed_out: user.into_iter().collect(),
                ..Default::default()
            }
        }
        Write::CreateToken { user, label } => Written {
            token: Some(auth::create_token(w, user, &label)?),
            ..Default::default()
        },
        Write::RevokeTokens { user, label } => Written {
            // La valeur rendue : `revoked`.
            values: vec![Value::Int(auth::revoke_tokens(w, user, label.as_deref())? as i64)],
            ..Default::default()
        },
        Write::Job(JobWrite::Retry {
            id,
            attempts,
            status,
            delay_micros,
        }) => {
            // Un travail déjà terminé (livré deux fois) ne bouge plus.
            if let Some(old) = jobs::load(w, id)?.filter(|j| j.state == State::Pending) {
                let mut new = old.clone();
                new.attempts = attempts;
                new.last_status = status;
                new.next_at = now.saturating_add(delay_micros);
                jobs::save(w, Some(&old), &new)?;
            }
            Written::default()
        }
        Write::Job(JobWrite::Settle {
            id,
            effect,
            values,
            attempts,
            status,
            body,
            json,
            ok,
        }) => {
            let Some(old) = jobs::load(w, id)?.filter(|j| j.state == State::Pending) else {
                return Ok(Written::default());
            };
            let mut new = old.clone();
            new.attempts = attempts;
            new.last_status = status;
            new.finished_at = now;
            new.state = if ok { State::Done } else { State::Failed };
            let call = effect
                .and_then(|ei| program.effects.get(ei))
                .and_then(|e| if ok { e.then.as_ref() } else { e.els.as_ref() });
            let mut out = Written::default();
            if let Some(call) = call {
                let a = &program.actions[call.action];
                let params = effects::call_params(call, a, &values, status, &body, json.as_deref());
                // Sans utilisateur, comme un travail planifié ; les travaux
                // qu'elle inscrit sont rattachés au compte de l'action qui a
                // fait `perform`. En échec (dont `batches_backlog`, quand ce
                // compte a déjà ses cent travaux par lots), l'action défait
                // ses propres écritures, le travail est `failed`, rien n'est
                // repris.
                match lingot_exec::run_followup(schema, w, a, params, old.user, now, real) {
                    Ok(done) => {
                        out.wake = done.performed > 0;
                        out.batches = done.batched > 0;
                    }
                    // La base elle-même a failli : rien n'est écrit, le
                    // travail reste en attente.
                    Err(ExecError::Store(e)) => return Err(ExecError::Store(e)),
                    Err(e) => {
                        new.state = State::Failed;
                        out.job_error = Some(format!("action `{}` failed: {}", a.name, crate::app::exec_code(&e)));
                    }
                }
            }
            jobs::save(w, Some(&old), &new)?;
            out
        }
        Write::Job(JobWrite::Forget { id, at, effect }) => {
            jobs::forget_fair(w, &effect, id, at)?;
            Written::default()
        }
        Write::Job(JobWrite::Purge) => {
            jobs::purge(w, now)?;
            lingot_exec::batches::purge(w, now)?;
            // Les sessions expirent à l'heure réelle, comme elles naissent.
            auth::sweep_sessions(w, real, auth::SWEEP_PASS)?;
            Written::default()
        }
        Write::Sync => Written::default(),
        Write::HistoryPurge { table, budget } => {
            let keep = schema.tables.get(table).and_then(|t| t.keep_days);
            match keep {
                // Horloge figée : rien d'automatique, comme `schedule`.
                Some(days) if clock.fixed().is_none() => {
                    let cutoff = now.saturating_sub(i64::from(days) * 86_400_000_000);
                    Written {
                        purged: Some(lingot_store::rows::purge_history(w, schema, table, cutoff, budget)?),
                        ..Default::default()
                    }
                }
                _ => Written {
                    skipped: true,
                    ..Default::default()
                },
            }
        }
        Write::CancelBatches(which) => Written {
            cancelled: match which {
                Cancel::Job(id) => lingot_exec::batches::cancel(w, id, now)?,
                Cancel::User(user) => Some(lingot_exec::batches::cancel_user(w, user, now)?),
            },
            ..Default::default()
        },
        Write::Batches { turn } => {
            let group = lingot_exec::batches::run_group(w, program, turn, Default::default(), now)?;
            Written {
                group: Some(group),
                ..Default::default()
            }
        }
        Write::Batch { id } => {
            let done = lingot_exec::batches::run_one(w, program, id, Default::default(), now)?;
            Written {
                batch: Some(done),
                ..Default::default()
            }
        }
    })
}

/// Réponse à une requête partie avant un changement de schéma.
pub const RELOADED: &str =
    "the source was reloaded and its tables changed while this request was running; send it again";

/// `program` lit-il et écrit-il les lignes au format de la base ?
pub fn same_schema(base: &Arc<Program>, program: &Program) -> bool {
    std::ptr::eq(&**base, program) || base.schema == program.schema
}

impl Writer {
    /// Démarre le fil d'écriture. `on_commit` est appelé après chaque
    /// validation réussie, avec ce qu'elle a fait (`Commit`). Le schéma de la
    /// base ne change pas pendant l'appel : les indices de `Commit::tables`
    /// sont ceux du programme que `base` désigne à cet instant.
    pub fn start(
        store: Arc<Store>,
        clock: Arc<Clock>,
        base: Arc<std::sync::RwLock<Arc<Program>>>,
        on_commit: impl Fn(&Commit) + Send + 'static,
    ) -> Writer {
        let (tx, rx) = mpsc::channel::<Msg>();
        let stats = Arc::new(crate::monitor::WriteStats::default());
        let counted = stats.clone();
        let spawned = std::thread::Builder::new().name("lingot-writer".into()).spawn(move || {
            // Un lot (`in batches`) rencontré en regroupant des écritures :
            // il attend la transaction suivante, qui sera la sienne.
            let mut held: Option<Job> = None;
            // Lots validés sans `fsync` depuis la dernière validation durable.
            let mut unsynced = 0u32;
            // Demande d'arrêt reçue en regroupant des écritures : honorée
            // après la validation de ce groupe.
            let mut stop: Option<oneshot::Sender<()>> = None;
            loop {
                if let Some(done) = stop.take() {
                    let _ = done.send(());
                    break;
                }
                let first = match held.take() {
                    Some(j) => j,
                    None => match rx.recv() {
                        Ok(Msg::Job(j)) => *j,
                        Ok(Msg::Stop(done)) => {
                            let _ = done.send(());
                            break;
                        }
                        Err(_) => break,
                    },
                };
                // Un lot ne partage sa transaction avec aucune écriture :
                // celles qui attendent passent après lui sans attendre le
                // suivant, et il ne retarde pas leur validation.
                let alone = matches!(
                    first.write,
                    Write::Batch { .. } | Write::Batches { .. } | Write::HistoryPurge { .. }
                );
                let mut jobs = vec![first];
                while !alone
                    && jobs.len() < MAX_BATCH
                    && let Ok(msg) = rx.try_recv()
                {
                    let j = match msg {
                        Msg::Job(j) => *j,
                        Msg::Stop(done) => {
                            stop = Some(done);
                            break;
                        }
                    };
                    if matches!(
                        j.write,
                        Write::Batch { .. } | Write::Batches { .. } | Write::HistoryPurge { .. }
                    ) {
                        held = Some(j);
                        break;
                    }
                    jobs.push(j);
                }
                let mut replies: Vec<(Reply, Result<Written, ExecError>, bool)> = Vec::with_capacity(jobs.len());
                // Tenu pour tout le lot : un rechargement qui migre attend sa
                // fin, et le lot suivant voit le nouveau schéma.
                let current = match base.read() {
                    Ok(b) => b,
                    Err(p) => p.into_inner(),
                };
                // Un lot se valide sans `fsync` : son curseur est dans sa
                // transaction, donc après une panne le travail reprend au
                // dernier lot durable, et chaque ligne reste traitée une
                // fois. La validation durable suivante (toute écriture
                // ordinaire, ou un lot sur `BATCH_SYNC_EVERY`) l'emporte.
                let durable = !alone || unsynced + 1 >= BATCH_SYNC_EVERY;
                unsynced = if durable { 0 } else { unsynced + 1 };
                let began = std::time::Instant::now();
                let count = jobs.len() as u64;
                let committed: Result<(), StoreError> = store.write(durable, |w| {
                    for job in jobs {
                        if !same_schema(&current, &job.program) {
                            replies.push((job.reply, Err(ExecError::Store(StoreError(RELOADED.into()))), false));
                            continue;
                        }
                        let mark = w.mark();
                        // Plafond propre à l'action (rapport n° 72, N4) : toutes
                        // les écritures attendent ce fil.
                        let cap = job.program.config.max_action_ms.saturating_mul(1000);
                        let budget = job.deadline.as_ref().map(|b| b.capped(cap));
                        let res = lingot_exec::with_cpu_budget(budget, || apply(w, &job.program, &clock, job.write));
                        if res.is_err() {
                            // Les fonctions défont déjà leurs écritures ; ceci
                            // garantit l'invariant quoi qu'il arrive.
                            w.rollback_to(mark)?;
                        }
                        // Ce que cette écriture laisse dans la transaction :
                        // relevé après l'annulation, donc rien pour un échec.
                        let tables = lingot_store::rows::take_written(w, &job.program.schema);
                        w.forget_undo();
                        replies.push((
                            job.reply,
                            res.map(|mut out| {
                                out.tables = tables;
                                out
                            }),
                            job.pin,
                        ));
                    }
                    Ok(())
                });
                let failed = replies.iter().filter(|(_, r, _)| r.is_err()).count() as u64;
                counted.record(began.elapsed().as_micros() as u64, count, failed, committed.is_ok());
                match committed {
                    Ok(()) => {
                        let any = |f: fn(&Written) -> bool| replies.iter().any(|(_, r, _)| r.as_ref().is_ok_and(f));
                        let mut tables: Vec<usize> = replies
                            .iter()
                            .filter_map(|(_, r, _)| r.as_ref().ok())
                            .flat_map(|w| w.tables.iter().copied())
                            .collect();
                        tables.sort_unstable();
                        tables.dedup();
                        let mut signed_out: Vec<u64> = replies
                            .iter()
                            .filter_map(|(_, r, _)| r.as_ref().ok())
                            .flat_map(|w| w.signed_out.iter().copied())
                            .collect();
                        signed_out.sort_unstable();
                        signed_out.dedup();
                        // Sous le verrou de `base` : les indices des tables
                        // sont lus avec le schéma qui les a produits, jamais
                        // avec celui d'un rechargement survenu entre-temps.
                        on_commit(&Commit {
                            tables,
                            signed_out,
                            everything: any(|w| w.everything),
                            wake: any(|w| w.wake),
                            batches: any(|w| w.batches),
                        });
                        for (_, res, pin) in replies.iter_mut() {
                            // Avant la transaction suivante : cette lecture
                            // ne voit que ce groupe validé.
                            if let (true, Ok(w)) = (*pin, res) {
                                w.snapshot = store.read().ok().map(Snapshot);
                            }
                        }
                        drop(current);
                        for (reply, res, _) in replies {
                            let _ = reply.send(res);
                        }
                    }
                    Err(e) => {
                        drop(current);
                        for (reply, _, _) in replies {
                            let _ = reply.send(Err(ExecError::Store(e.clone())));
                        }
                    }
                }
            }
        });
        // Sans fil d'écriture, le serveur ne peut rien faire d'utile.
        spawned.expect("cannot start the writer thread");
        Writer { tx, stats }
    }

    pub async fn send(&self, program: Arc<Program>, write: Write) -> Result<Written, ExecError> {
        self.send_with(program, write, false).await
    }

    /// Comme `send`, et la réponse emporte une lecture ouverte juste après
    /// la validation (`Written::snapshot`).
    pub async fn send_pinned(&self, program: Arc<Program>, write: Write) -> Result<Written, ExecError> {
        self.send_with(program, write, true).await
    }

    async fn send_with(&self, program: Arc<Program>, write: Write, pin: bool) -> Result<Written, ExecError> {
        let (reply, rx) = oneshot::channel();
        let closed = || ExecError::Store(StoreError("writer stopped".into()));
        self.tx
            .send(Msg::Job(Box::new(Job {
                program,
                write,
                reply,
                pin,
                deadline: crate::app::current_deadline(),
            })))
            .map_err(|_| closed())?;
        rx.await.map_err(|_| closed())?
    }

    /// Arrête le fil d'écriture : rend la main quand la transaction en cours
    /// et les écritures déjà en file sont validées. Ensuite le fil n'ouvre
    /// plus aucune transaction, et `send` rend une erreur.
    pub async fn stop(&self) {
        let (done, stopped) = oneshot::channel();
        if self.tx.send(Msg::Stop(done)).is_ok() {
            // Fil déjà terminé : l'émetteur est lâché, rien à attendre.
            let _ = stopped.await;
        }
    }
}

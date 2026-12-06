//! Fil d'écriture. redb n'a qu'un écrivain : toutes les écritures passent par
//! ce fil, qui regroupe celles en attente dans une transaction. Une seule
//! validation durable (`fsync`) sert tout le lot ; chaque écriture qui échoue
//! est défaite par son journal d'annulation sans toucher aux autres. La
//! réponse ne part qu'après la validation.

use crate::clock::Clock;
use lingot_check::ir::{Policy, Program, Value};
use lingot_exec::{AuthInput, ExecError, auth, run_action_operator, run_action_with};
use lingot_store::value::now_micros;
use lingot_store::{Store, StoreError, WriteTx};
use std::sync::Arc;
use std::sync::mpsc;
use tokio::sync::oneshot;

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
    CloseSession {
        token: String,
    },
    CreateToken {
        user: u64,
        label: String,
    },
}

#[derive(Debug, Default)]
pub struct Written {
    /// Valeurs de `return`.
    pub values: Vec<Value>,
    /// Nouvelle session à poser en cookie.
    pub session: Option<String>,
    pub token: Option<String>,
    /// Travail planifié non exécuté : l'horloge est figée.
    pub skipped: bool,
    /// L'écriture a touché des lignes que la source peut lire : les pages
    /// en direct sont prévenues. Faux pour une action sans effet, une
    /// session ou un jeton.
    pub changed: bool,
}

type Reply = oneshot::Sender<Result<Written, ExecError>>;

struct Job {
    program: Arc<Program>,
    write: Write,
    reply: Reply,
}

#[derive(Clone)]
pub struct Writer {
    tx: mpsc::Sender<Job>,
}

/// Taille maximale d'un lot.
const MAX_BATCH: usize = 512;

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
        } => {
            let a = &program.actions[action];
            let before = w.mark();
            let done = run_action_with(schema, w, a, params, user, operator, now, real, &prepared)?;
            let changed = w.mark() != before;
            // `auth_signup` ou `auth_login` réussi : la session s'ouvre dans
            // la même transaction, et expire à l'heure réelle.
            let session = match done.session_for {
                Some(user) => Some(auth::create_session(w, user, real)?),
                None => None,
            };
            Written {
                values: done.values,
                session,
                changed,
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
            let params = a.params.iter().map(|p| p.default.clone()).collect();
            let before = w.mark();
            let values = run_action_operator(schema, w, a, params, now, real)?;
            Written {
                values,
                changed: w.mark() != before,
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
                // L'heure de la source change : ce qui en dépend aussi.
                changed: true,
                ..Default::default()
            }
        }
        Write::Signup { email, hash } => {
            // `auth_user.created_at` se lit depuis la source : horloge de la
            // source. La session, elle, expire à l'heure réelle.
            let user = auth::create_user(w, schema, &email, &hash, now)?;
            Written {
                session: Some(auth::create_session(w, user, real)?),
                // `auth_user` se lit depuis la source.
                changed: true,
                ..Default::default()
            }
        }
        Write::OpenSession { user } => Written {
            session: Some(auth::create_session(w, user, real)?),
            ..Default::default()
        },
        Write::CloseSession { token } => {
            auth::delete_session(w, &token)?;
            Written::default()
        }
        Write::CreateToken { user, label } => Written {
            token: Some(auth::create_token(w, user, &label)?),
            ..Default::default()
        },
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
    /// validation réussie.
    pub fn start(
        store: Arc<Store>,
        clock: Arc<Clock>,
        base: Arc<std::sync::RwLock<Arc<Program>>>,
        on_commit: impl Fn(bool) + Send + 'static,
    ) -> Writer {
        let (tx, rx) = mpsc::channel::<Job>();
        let spawned = std::thread::Builder::new().name("lingot-writer".into()).spawn(move || {
            while let Ok(first) = rx.recv() {
                let mut jobs = vec![first];
                while jobs.len() < MAX_BATCH
                    && let Ok(j) = rx.try_recv()
                {
                    jobs.push(j);
                }
                let mut replies: Vec<(Reply, Result<Written, ExecError>)> = Vec::with_capacity(jobs.len());
                // Tenu pour tout le lot : un rechargement qui migre attend sa
                // fin, et le lot suivant voit le nouveau schéma.
                let current = match base.read() {
                    Ok(b) => b,
                    Err(p) => p.into_inner(),
                };
                let committed: Result<(), StoreError> = store.write(true, |w| {
                    for job in jobs {
                        if !same_schema(&current, &job.program) {
                            replies.push((job.reply, Err(ExecError::Store(StoreError(RELOADED.into())))));
                            continue;
                        }
                        let mark = w.mark();
                        let res = apply(w, &job.program, &clock, job.write);
                        if res.is_err() {
                            // Les fonctions défont déjà leurs écritures ; ceci
                            // garantit l'invariant quoi qu'il arrive.
                            w.rollback_to(mark)?;
                        }
                        w.forget_undo();
                        replies.push((job.reply, res));
                    }
                    Ok(())
                });
                drop(current);
                match committed {
                    Ok(()) => {
                        on_commit(replies.iter().any(|(_, r)| r.as_ref().is_ok_and(|w| w.changed)));
                        for (reply, res) in replies {
                            let _ = reply.send(res);
                        }
                    }
                    Err(e) => {
                        for (reply, _) in replies {
                            let _ = reply.send(Err(ExecError::Store(e.clone())));
                        }
                    }
                }
            }
        });
        // Sans fil d'écriture, le serveur ne peut rien faire d'utile.
        spawned.expect("cannot start the writer thread");
        Writer { tx }
    }

    pub async fn send(&self, program: Arc<Program>, write: Write) -> Result<Written, ExecError> {
        let (reply, rx) = oneshot::channel();
        let closed = || ExecError::Store(StoreError("writer stopped".into()));
        self.tx.send(Job { program, write, reply }).map_err(|_| closed())?;
        rx.await.map_err(|_| closed())?
    }
}

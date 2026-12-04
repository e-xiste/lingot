//! Fil d'écriture. redb n'a qu'un écrivain : toutes les écritures passent par
//! ce fil, qui regroupe celles en attente dans une transaction. Une seule
//! validation durable (`fsync`) sert tout le lot ; chaque écriture qui échoue
//! est défaite par son journal d'annulation sans toucher aux autres. La
//! réponse ne part qu'après la validation.

use lingot_check::ir::{Program, Value};
use lingot_exec::{ExecError, auth, run_action};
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

fn apply(w: &WriteTx, program: &Program, write: Write) -> Result<Written, ExecError> {
    let now = now_micros();
    let schema = &program.schema;
    Ok(match write {
        Write::Action { action, params, user } => Written {
            values: run_action(schema, w, &program.actions[action], params, user, now)?,
            ..Default::default()
        },
        Write::Signup { email, hash } => {
            let user = auth::create_user(w, schema, &email, &hash, now)?;
            Written {
                session: Some(auth::create_session(w, user, now)?),
                ..Default::default()
            }
        }
        Write::OpenSession { user } => Written {
            session: Some(auth::create_session(w, user, now)?),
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

impl Writer {
    /// Démarre le fil d'écriture. `on_commit` est appelé après chaque
    /// validation réussie.
    pub fn start(store: Arc<Store>, on_commit: impl Fn() + Send + 'static) -> Writer {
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
                let committed: Result<(), StoreError> = store.write(true, |w| {
                    for job in jobs {
                        let mark = w.mark();
                        let res = apply(w, &job.program, job.write);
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
                match committed {
                    Ok(()) => {
                        on_commit();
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

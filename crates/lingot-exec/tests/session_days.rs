//! `[auth] session_days` (issue #6) : la règle de validité d'une session
//! suit la durée réglée. Fichier à part : la durée est un réglage du
//! processus, et `actions.rs` essaie la durée par défaut.
mod common;
use common::*;
use lingot_exec::{ExecError, auth};

#[test]
fn a_session_lives_as_many_days_as_declared() {
    let app = App::new("session-days");
    let s = &app.p.schema;
    let hash = auth::hash_password("12345678");
    let (uid, session) = app
        .store
        .write(true, |w| -> Result<_, ExecError> {
            let uid = auth::create_user(w, s, "ana@example.org", &hash, now())?;
            Ok((uid, auth::create_session(w, uid, now())?))
        })
        .unwrap();
    let r = app.store.read().unwrap();
    let day = 24 * 3600 * 1_000_000_i64;
    auth::set_session_days(400);
    assert_eq!(auth::session_user(&r, &session, now() + 399 * day), Ok(Some(uid)));
    assert_eq!(auth::session_user(&r, &session, now() + 401 * day), Ok(None));
    auth::set_session_days(1);
    assert_eq!(auth::session_user(&r, &session, now() + 2 * day), Ok(None), "shortened");
    auth::set_session_days(30);
}

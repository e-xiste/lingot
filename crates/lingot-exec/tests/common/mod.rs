//! Outils communs aux tests de l'exécuteur : programme de la référence, base
//! temporaire.
#![allow(dead_code)]

use lingot_check::ir::*;
use lingot_exec::{ExecError, ViewResult, auth, run_action, run_view};
use lingot_store::Store;
use std::path::PathBuf;

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn program() -> Program {
    let res = lingot_check::check_dir(&root().join("reference/todo/app")).unwrap();
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

pub fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-exec-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 2026-12-04T12:00:00Z
pub fn now() -> i64 {
    lingot_store::value::parse_timestamp("2026-12-04T12:00:00Z").unwrap()
}

pub fn today() -> i32 {
    lingot_store::value::parse_date("2026-12-04").unwrap()
}

/// Contenu de tous les arbres : (nom, paires clé-valeur).
pub type Dump = Vec<(String, Vec<(Vec<u8>, Vec<u8>)>)>;

pub struct App {
    pub p: Program,
    pub store: Store,
}

impl App {
    pub fn new(name: &str) -> App {
        let p = program();
        let store = Store::open(&tmp(name).join("db.redb"), &p.schema.trees, 64 << 20).unwrap();
        App { p, store }
    }

    pub fn view_at(
        &self,
        name: &str,
        params: &[Value],
        user: Option<u64>,
        cursor: Option<&str>,
    ) -> Result<ViewResult, ExecError> {
        let v = &self.p.views[self.p.view(name).unwrap_or_else(|| panic!("no view {name}"))];
        let r = self.store.read().unwrap();
        run_view(&self.p.schema, &r, v, params, user, cursor, now())
    }

    pub fn view(&self, name: &str, params: &[Value], user: u64) -> Result<Vec<Vec<Value>>, ExecError> {
        self.view_at(name, params, Some(user), None).map(|r| r.rows)
    }

    pub fn act(&self, name: &str, params: &[Value], user: Option<u64>) -> Result<Vec<Value>, ExecError> {
        let a = &self.p.actions[self.p.action(name).unwrap_or_else(|| panic!("no action {name}"))];
        assert_eq!(a.params.len(), params.len(), "{name}");
        self.store
            .write(true, |w| run_action(&self.p.schema, w, a, params.to_vec(), user, now()))
    }

    /// Crée un utilisateur sans hacher (les tests n'ont pas besoin d'Argon2).
    pub fn user(&self, email: &str) -> u64 {
        self.store
            .write(true, |w| auth::create_user(w, &self.p.schema, email, "x", now()))
            .unwrap()
    }

    /// Nombre total de clés, tous arbres confondus sauf le journal et `meta`.
    pub fn fingerprint(&self) -> Dump {
        use lingot_store::Reader;
        let r = self.store.read().unwrap();
        let mut out = Vec::new();
        for (i, name) in self.p.schema.trees.iter().enumerate() {
            let mut items = Vec::new();
            r.scan(
                i,
                std::ops::Bound::Unbounded,
                std::ops::Bound::Unbounded,
                &mut |k, v| {
                    items.push((k.to_vec(), v.to_vec()));
                    Ok(true)
                },
            )
            .unwrap();
            out.push((name.clone(), items));
        }
        out
    }
}

pub fn id(n: u64) -> Value {
    Value::Id(n)
}
pub fn text(s: &str) -> Value {
    Value::text(s)
}
pub fn failed(code: &str) -> ExecError {
    ExecError::Failed(code.to_string())
}

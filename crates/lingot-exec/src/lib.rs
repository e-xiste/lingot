//! lingot-exec : interprétation des plans de vues et des actions, évaluation
//! des règles d'accès, authentification.

pub mod action;
pub mod auth;
pub mod bind;
pub mod eval;

pub use action::{run_action, run_action_at, run_action_operator};
pub use eval::{Exec, ExecError, Rows, Slots, ViewResult, check_policy, run_view, run_view_operator};

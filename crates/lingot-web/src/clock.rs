//! Horloge de la source. `now()`, `today()`, les défauts `default now()` et
//! tout calcul de la source lisent l'heure ici, et nulle part ailleurs.
//! L'opérateur peut la figer (`clock_set`) : elle n'avance alors plus.
//!
//! Les sessions, les jetons, la limite de connexion, les journaux et les
//! `ETag` ne passent pas par elle : ils gardent l'heure réelle.
//!
//! L'état vit dans la mémoire du processus, réel au démarrage. La lecture est
//! un chargement atomique, sans verrou.

use lingot_store::value::now_micros;
use std::sync::atomic::{AtomicI64, Ordering};

/// Aucun instant valide ne vaut `i64::MIN` (les instants vont de l'an 0 à
/// l'an 9999) : c'est la marque de l'horloge réelle.
const REAL: i64 = i64::MIN;

#[derive(Debug)]
pub struct Clock {
    fixed: AtomicI64,
}

impl Default for Clock {
    fn default() -> Self {
        Clock::new()
    }
}

impl Clock {
    /// Une horloge réelle.
    pub const fn new() -> Clock {
        Clock {
            fixed: AtomicI64::new(REAL),
        }
    }

    /// Fige l'horloge à `at` (microsecondes), ou la rend réelle.
    pub fn set(&self, at: Option<i64>) {
        self.fixed.store(at.unwrap_or(REAL), Ordering::Release);
    }

    /// L'instant figé, s'il y en a un.
    pub fn fixed(&self) -> Option<i64> {
        match self.fixed.load(Ordering::Acquire) {
            REAL => None,
            at => Some(at),
        }
    }

    /// L'instant que voit la source quand l'heure réelle est `real` : pour
    /// l'appelant qui a déjà lu l'heure réelle (sessions), une seule lecture
    /// du système.
    pub fn at(&self, real: i64) -> i64 {
        self.fixed().unwrap_or(real)
    }

    /// L'instant que voit la source, maintenant.
    pub fn now(&self) -> i64 {
        self.fixed().unwrap_or_else(now_micros)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fixed_clock_does_not_move_and_can_go_back() {
        let clock = Clock::new();
        let real = now_micros();
        assert_eq!(clock.fixed(), None);
        assert_eq!(clock.at(real), real);
        assert!(clock.now() >= real);
        clock.set(Some(1_000));
        assert_eq!(
            (clock.fixed(), clock.at(real), clock.now()),
            (Some(1_000), 1_000, 1_000)
        );
        // Elle recule sans difficulté.
        clock.set(Some(-5));
        assert_eq!(clock.now(), -5);
        clock.set(None);
        assert_eq!(clock.fixed(), None);
        assert!(clock.now() >= real);
    }
}

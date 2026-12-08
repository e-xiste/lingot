//! Composants d'interface d'une application Lingot (8 décembre 2026).
//!
//! La feuille de style d'une application est produite à la vérification,
//! sans Node : jetons du thème Aura d'ExhaustiveUI (`theme`), CSS des
//! composants (`components`, `css`), sous-ensemble fermé des utilitaires de
//! Tailwind 4 (`utilities`), assemblés par `sheet`. Seul ce que les gabarits
//! emploient est émis.
//!
//! Données reprises d'ExhaustiveUI (MIT : e-xiste, OpenNG, PrimeTek) et de
//! Tailwind CSS (MIT : Tailwind Labs), voir `data/LICENSE-THIRD-PARTY`.

pub mod components;
pub mod css;
pub mod gzip;
pub mod sheet;
pub mod theme;
pub mod utilities;

/// Préfixe des classes des composants : réservé, jamais écrit à la main.
pub const CLASS_PREFIX: &str = "ui-";

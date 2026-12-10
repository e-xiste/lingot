//! Composants d'interface, tranche 4 (9 décembre 2026) : thèmes Lara,
//! Material et Nora, budgets tenus par chacun, `[ui] theme` vérifié.

use lingot_ui::sheet::{Config, Usage, build};
use lingot_ui::theme::{Mode, PALETTES, THEMES};

fn everything() -> Usage {
    let mut u = Usage::default();
    for c in lingot_ui::components::COMPONENTS {
        u.components.insert(c.name.to_string());
        u.classes.extend(c.base.iter().map(|s| s.to_string()));
        for (_, opts) in c.groups {
            u.classes.extend(opts.iter().map(|o| o.1.to_string()));
        }
    }
    for extra in ["ui-invalid", "ui-avatar-letter", "ui-avatar-image", "ui-message-info"] {
        u.classes.insert(extra.into());
    }
    u
}

/// Chaque thème, avec tous les composants et toutes leurs options, tient
/// dans les cinq sixièmes du budget par défaut, comme Aura (rapport n° 46,
/// M7). Deux tiers jusqu'à la tranche 5 (10 décembre 2026, changement
/// délibéré consigné dans `docs/08-decisions.md`).
#[test]
fn every_theme_fits_the_default_budget() {
    let u = everything();
    for theme in THEMES {
        for mode in [Mode::Auto, Mode::Light, Mode::Dark] {
            let cfg = Config {
                theme: theme.to_string(),
                primary: "indigo".into(),
                mode,
            };
            let sheet = build(&cfg, &u).unwrap_or_else(|e| panic!("{theme}: {e}"));
            let zipped = lingot_ui::gzip::gzip(sheet.css.as_bytes()).len();
            let raw = sheet.css.len();
            if mode == Mode::Auto {
                eprintln!("{theme}: {raw} B, {zipped} B gzip");
            }
            assert!(raw * 6 <= lingot_check::ir::UI_MAX_CSS_BYTES * 5, "{theme} {raw} B");
            assert!(
                zipped * 6 <= lingot_check::ir::UI_MAX_CSS_GZIP_BYTES * 5,
                "{theme} {zipped} B gzip"
            );
            assert!(!sheet.css.contains("dt("), "{theme}");
        }
    }
}

/// Chaque thème se résout pour chaque couleur primaire, et les thèmes
/// donnent des feuilles différentes : le choix agit.
#[test]
fn every_theme_builds_for_every_palette_and_differs() {
    let u = everything();
    let mut seen = std::collections::BTreeSet::new();
    for theme in THEMES {
        for primary in PALETTES {
            let cfg = Config {
                theme: theme.to_string(),
                primary: primary.to_string(),
                mode: Mode::Auto,
            };
            let sheet = build(&cfg, &u).unwrap_or_else(|e| panic!("{theme} {primary}: {e}"));
            if *primary == "indigo" {
                assert!(
                    seen.insert(sheet.hash.clone()),
                    "{theme} gives the same sheet as another theme"
                );
            }
        }
    }
    assert_eq!(seen.len(), 4);
}

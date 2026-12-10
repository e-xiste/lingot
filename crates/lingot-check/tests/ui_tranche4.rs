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

/// Chaque thème se construit avec tous les composants et toutes leurs
/// options, sans jeton non résolu, et pèse à peu près comme Aura (un quart
/// de plus au maximum) : un thème n'est pas un surcoût caché. Le poids
/// absolu se juge dans `tests/ui_weights.rs` depuis le 10 décembre 2026
/// (changement délibéré consigné dans `docs/08-decisions.md`).
#[test]
fn every_theme_builds_and_weighs_like_aura() {
    let u = everything();
    let weight = |theme: &str, mode: Mode| {
        let cfg = Config {
            theme: theme.to_string(),
            primary: "indigo".into(),
            mode,
        };
        let sheet = build(&cfg, &u).unwrap_or_else(|e| panic!("{theme}: {e}"));
        let zipped = lingot_ui::gzip::gzip(sheet.css.as_bytes()).len();
        (sheet, zipped)
    };
    for theme in THEMES {
        for mode in [Mode::Auto, Mode::Light, Mode::Dark] {
            let (sheet, zipped) = weight(theme, mode);
            let aura = weight("aura", mode).1;
            if mode == Mode::Auto {
                eprintln!("{theme}: {} B, {zipped} B gzip", sheet.css.len());
            }
            assert!(zipped * 4 <= aura * 5, "{theme} {zipped} B gzip, aura {aura}");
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

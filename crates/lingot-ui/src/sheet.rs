//! La feuille de style d'une application, bâtie à la vérification.
//!
//! Ordre des couches : `theme` (variables), `base` (preflight de Tailwind,
//! base de Lingot), `components` (ExhaustiveUI), `utilities` (Tailwind).
//! Une classe utilitaire l'emporte donc sur le style d'un composant, comme
//! dans une application ExhaustiveUI qui range ses couches ainsi.

use crate::css::{self, Item};
use crate::theme::{self, Mode, Resolver, Scheme, TokenError, Vars};
use crate::utilities;
use std::collections::{BTreeMap, BTreeSet};

/// `[ui]` de `lingot.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub theme: String,
    /// Palette de la couleur primaire.
    pub primary: String,
    pub mode: Mode,
}

/// Ce que les gabarits emploient.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Composants (`button`, `input`...).
    pub components: BTreeSet<String>,
    /// Classes `ui-*` posées par les composants.
    pub classes: BTreeSet<String>,
    /// Classes utilitaires, variantes comprises, déjà vérifiées.
    pub utilities: BTreeSet<String>,
    /// Les classes `ui-button*` de chaque bouton de l'application (12
    /// décembre 2026) : une règle qui en combine plusieurs sur un élément
    /// (`.ui-button-outlined.ui-button-danger`) n'entre dans la feuille que
    /// si un bouton les porte ensemble. `None` : toutes les combinaisons.
    pub together: Option<BTreeSet<Vec<String>>>,
}

/// Feuille produite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub css: String,
    /// Empreinte du contenu : 16 chiffres hexadécimaux, le nom servi.
    pub hash: String,
}

/// CSS des composants repris tels quels d'ExhaustiveUI.
const EXHAUSTIVE: &[(&str, &str)] = &[
    ("button", include_str!("../data/exhaustive/button.css")),
    ("input", include_str!("../data/exhaustive/inputtext.css")),
    ("textarea", include_str!("../data/exhaustive/textarea.css")),
    ("tag", include_str!("../data/exhaustive/tag.css")),
    ("badge", include_str!("../data/exhaustive/badge.css")),
    ("avatar", include_str!("../data/exhaustive/avatar.css")),
];
const NATIVE: &str = include_str!("../data/native.css");
/// Composants riches de la tranche 2 (9 décembre 2026).
const RICH: &str = include_str!("../data/rich.css");
/// Données et navigation, tranche 3 (9 décembre 2026) : tableau, pagination,
/// fil d'Ariane, étapes, progression, squelette, état vide, menu latéral.
const DATA: &str = include_str!("../data/data.css");
/// Calendrier du sélecteur de date (module `datepicker`).
const CALENDAR: &str = include_str!("../data/datepicker.css");
/// Blocs de code coloré (`{{#code}}`, 9 décembre 2026).
const CODE: &str = include_str!("../data/code.css");
/// Interface riche, tranche 2 (10 décembre 2026) : texte Markdown rendu,
/// champ Markdown, tableau éditable.
const EDITOR: &str = include_str!("../data/editor.css");
/// Interface riche, tranche 3 (10 décembre 2026) : choix multiple et
/// référence par recherche.
const PICKER: &str = include_str!("../data/picker.css");
/// Tranche 5 (10 décembre 2026) : séparateur, groupe de champs, panneau,
/// pastille, champs composés, libellés flottants, curseur, boutons à choix,
/// liste, chronologie, groupe de boutons, retour en haut, zone défilante,
/// barre d'outils, carrousel, arbre, tableau empilé, champ d'heure.
const COMPOSITION: &str = include_str!("../data/composition.css");
/// Carte (10 décembre 2026) : `ui="map"`, mise en page de Leaflet comprise.
const MAP: &str = include_str!("../data/map.css");
/// Tranche 6 (12 décembre 2026) : mot de passe, code à usage unique, note
/// en étoiles, bannière de profil, agenda.
const TRANCHE6: &str = include_str!("../data/tranche6.css");
/// Graphiques (14 décembre 2026) : `ui="chart"`, écrit par le serveur.
const CHART: &str = include_str!("../data/chart.css");
const BASE: &str = include_str!("../data/base.css");

/// Empreinte FNV-1a 64 bits.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn resolve_dt(items: Vec<Item>, r: &Resolver, mode: Mode, vars: &mut Vars) -> Result<Vec<Item>, TokenError> {
    css::map_bodies(items, &mut |body| {
        css::replace_dt(body, &mut |key| r.dt(key, mode, vars))
    })
}

/// Variables lues par une valeur (`var(--x)` → `--x`).
fn reads(value: &str, out: &mut BTreeSet<String>) {
    let mut rest = value;
    while let Some(at) = rest.find("var(--") {
        let tail = &rest[at + 4..];
        let end = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .unwrap_or(tail.len());
        out.insert(tail[..end].to_string());
        rest = &tail[end..];
    }
}

/// Bâtit la feuille. Une erreur est un défaut des données du thème.
pub fn build(cfg: &Config, usage: &Usage) -> Result<Sheet, TokenError> {
    let tokens = theme::lingot(&cfg.theme);
    let r = Resolver::new(&tokens, &cfg.primary);
    let mut vars = Vars::default();

    // Composants : ExhaustiveUI tel quel, puis les adaptations natives.
    let mut first: Vec<Item> = Vec::new();
    for (name, text) in EXHAUSTIVE {
        if usage.components.contains(*name) {
            let items = css::parse(text);
            first.extend(match &usage.together {
                Some(t) if *name == "button" => css::prune_together(items, t),
                _ => items,
            });
        }
    }
    let mut src = String::new();
    src.push_str(NATIVE);
    src.push('\n');
    src.push_str(RICH);
    src.push('\n');
    src.push_str(DATA);
    src.push('\n');
    src.push_str(CALENDAR);
    src.push('\n');
    src.push_str(CODE);
    src.push('\n');
    src.push_str(EDITOR);
    src.push('\n');
    src.push_str(PICKER);
    src.push('\n');
    src.push_str(COMPOSITION);
    src.push_str(MAP);
    src.push('\n');
    src.push_str(TRANCHE6);
    src.push('\n');
    src.push_str(CHART);
    first.extend(css::parse(&src));
    let components = css::prune(first, &usage.classes);
    let components = resolve_dt(components, &r, cfg.mode, &mut vars)?;

    let base = resolve_dt(css::parse(BASE), &r, cfg.mode, &mut vars)?;
    let utils = utilities::generate(&usage.utilities, cfg.mode);

    // Variables à définir, de proche en proche.
    let mut wanted: BTreeSet<String> = vars.tailwind.clone();
    wanted.extend(utils.vars.iter().cloned());
    wanted.extend(utilities::preflight_vars().iter().map(|v| v.to_string()));
    for (light, dark) in vars.defs.values() {
        reads(light, &mut wanted);
        reads(dark, &mut wanted);
    }
    let (sa, sb) = match cfg.mode {
        Mode::Auto => (Scheme::Light, Scheme::Dark),
        Mode::Light => (Scheme::Light, Scheme::Light),
        Mode::Dark => (Scheme::Dark, Scheme::Dark),
    };
    let mut defs: BTreeMap<String, (String, String)> = vars.defs.clone();
    let mut todo: Vec<String> = wanted.into_iter().collect();
    while let Some(var) = todo.pop() {
        if defs.contains_key(&var) || var.starts_with("--tw-") {
            continue;
        }
        let (a, b) = match r.tailwind_value(&var, sa) {
            Some(a) => (a?, r.tailwind_value(&var, sb).unwrap_or_else(|| Ok(String::new()))?),
            None => match utilities::theme_value(&var) {
                Some(v) => (v.to_string(), v.to_string()),
                None => {
                    return Err(TokenError::Unknown {
                        token: var.clone(),
                        from: "stylesheet".into(),
                    });
                }
            },
        };
        let mut more = BTreeSet::new();
        reads(&a, &mut more);
        reads(&b, &mut more);
        todo.extend(more.into_iter().filter(|v| !defs.contains_key(v)));
        defs.insert(var, (a, b));
    }

    let mut out =
        String::from("/*! Lingot. ExhaustiveUI (MIT: e-xiste, OpenNG, PrimeTek). Tailwind CSS (MIT: Tailwind Labs) */");
    out.push_str("@layer theme,base,components,utilities;");
    let scheme = match cfg.mode {
        Mode::Auto => "light dark",
        Mode::Light => "light",
        Mode::Dark => "dark",
    };
    out.push_str(":root{color-scheme:");
    out.push_str(scheme);
    for (name, (a, _)) in &defs {
        out.push(';');
        out.push_str(name);
        out.push(':');
        out.push_str(&css::minify(a));
    }
    out.push('}');
    let dark: Vec<(&String, &String)> = defs
        .iter()
        .filter(|(_, (a, b))| a != b)
        .map(|(n, (_, b))| (n, b))
        .collect();
    if cfg.mode == Mode::Auto && !dark.is_empty() {
        out.push_str("@media (prefers-color-scheme:dark){:root{");
        let body: Vec<String> = dark.iter().map(|(n, v)| format!("{n}:{}", css::minify(v))).collect();
        out.push_str(&body.join(";"));
        out.push_str("}}");
    }
    out.push_str("@layer base{");
    out.push_str(&css::minify(&utils.tw_init));
    css::write(&css::parse(utilities::preflight()), &mut out);
    css::write(&base, &mut out);
    out.push('}');
    let mut comp = String::new();
    css::write(&components, &mut comp);
    if !comp.is_empty() {
        out.push_str("@layer components{");
        out.push_str(&comp);
        out.push('}');
    }
    if !utils.css.is_empty() {
        out.push_str("@layer utilities{");
        out.push_str(&css::minify(&utils.css));
        out.push('}');
    }
    let hash = format!("{:016x}", fnv1a(out.as_bytes()));
    Ok(Sheet { css: out, hash })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(comps: &[&str], classes: &[&str], utils: &[&str]) -> Usage {
        Usage {
            components: comps.iter().map(|s| s.to_string()).collect(),
            classes: classes.iter().map(|s| s.to_string()).collect(),
            utilities: utils.iter().map(|s| s.to_string()).collect(),
            together: None,
        }
    }

    fn cfg(mode: Mode) -> Config {
        Config {
            theme: "aura".into(),
            primary: "emerald".into(),
            mode,
        }
    }

    #[test]
    fn only_what_is_used_is_emitted() {
        let s = build(&cfg(Mode::Auto), &usage(&["button"], &["ui-button"], &["p-4"])).unwrap();
        assert!(s.css.contains(".ui-button{"), "{}", s.css);
        assert!(!s.css.contains("ui-button-outlined"));
        assert!(!s.css.contains("ui-inputtext"));
        assert!(s.css.contains(".p-4{padding:calc(var(--spacing) * 4)}"), "{}", s.css);
        assert!(s.css.contains("--spacing:0.25rem"));
        assert!(s.css.contains("--color-primary:#047857"));
        // Le mode sombre redéfinit ce qui change, et seulement cela.
        assert!(s.css.contains("@media (prefers-color-scheme:dark){:root{"));
        assert!(s.css.contains("--color-primary:#34d399"));
        assert!(!s.css.contains("--color-red-500"));
        assert!(!s.css.contains("dt("));
        assert_eq!(s.hash.len(), 16);
    }

    /// 12 décembre 2026 : une variante combinée n'entre dans la feuille que
    /// si un bouton porte ses classes ensemble.
    #[test]
    fn a_combined_button_variant_needs_one_button_that_carries_it() {
        let classes = [
            "ui-button",
            "ui-button-outlined",
            "ui-button-text",
            "ui-button-danger",
            "ui-button-secondary",
        ];
        let mut u = usage(&["button"], &classes, &[]);
        let all = build(&cfg(Mode::Auto), &u).unwrap().css;
        assert!(
            all.contains(".ui-button-text.ui-button-danger{"),
            "without element sets, every combination"
        );
        u.together = Some(
            [
                vec!["ui-button", "ui-button-outlined", "ui-button-danger"],
                vec!["ui-button", "ui-button-text", "ui-button-secondary"],
            ]
            .iter()
            .map(|e| e.iter().map(|c| c.to_string()).collect())
            .collect(),
        );
        let s = build(&cfg(Mode::Auto), &u).unwrap().css;
        for kept in [
            ".ui-button-outlined.ui-button-danger{",
            ".ui-button-text.ui-button-secondary{",
            ".ui-button-danger{",
            ".ui-button-text:not(:disabled):hover{",
        ] {
            assert!(s.contains(kept), "{kept} is used");
        }
        for gone in [
            ".ui-button-text.ui-button-danger",
            ".ui-button-outlined.ui-button-secondary",
        ] {
            assert!(!s.contains(gone), "{gone} is on no button");
        }
        assert!(s.len() < all.len());
    }

    #[test]
    fn a_single_scheme_has_no_dark_block() {
        let s = build(&cfg(Mode::Light), &usage(&["input"], &["ui-inputtext"], &[])).unwrap();
        assert!(!s.css.contains("prefers-color-scheme"));
        assert!(s.css.contains("color-scheme:light;"));
        // Contour des champs : `surface.500` dans les deux modes, et non
        // `surface.300` / `surface.600` d'Aura (rapport n° 46, M5 ; essai
        // modifié le 8 décembre 2026, voir docs/08-decisions.md).
        assert!(s.css.contains("--color-surface-500:#64748b"), "{}", s.css);
        let d = build(&cfg(Mode::Dark), &usage(&["input"], &["ui-inputtext"], &[])).unwrap();
        assert!(d.css.contains("--color-surface-500:#71717a"), "{}", d.css);
    }

    #[test]
    fn every_component_and_option_resolves() {
        let mut u = Usage::default();
        for c in crate::components::COMPONENTS {
            u.components.insert(c.name.to_string());
            u.classes.extend(c.base.iter().map(|s| s.to_string()));
            for (_, opts) in c.groups {
                u.classes.extend(opts.iter().map(|o| o.1.to_string()));
            }
        }
        for extra in ["ui-invalid", "ui-avatar-letter", "ui-avatar-image", "ui-message-info"] {
            u.classes.insert(extra.into());
        }
        for mode in [Mode::Auto, Mode::Light, Mode::Dark] {
            let s = build(&cfg(mode), &u).unwrap();
            assert!(!s.css.contains("dt("));
            assert!(!s.css.contains("{form"), "unresolved token");
        }
    }
}

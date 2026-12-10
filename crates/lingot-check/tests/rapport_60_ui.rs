//! Rapport du testeur n° 60, composants (10 décembre 2026) : la feuille de
//! style jugée pour les quatre thèmes, en clair et en sombre.
//!
//! - M6, M7 : toute règle de focus clavier trace un repère visible (un
//!   contour d'au moins 1 px d'une couleur opaque, ou une ombre).
//! - M9 : les composants qui portent un texte libre le coupent.
//! - m14 : le repère d'une chronologie a un fond dans chaque thème.
//! - m23 : la flèche d'une liste déroulante suit le sens de lecture.

use lingot_ui::sheet::{Config, Usage, build};
use lingot_ui::theme::{Mode, THEMES};
use std::collections::BTreeMap;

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

fn sheet(theme: &str, mode: Mode) -> String {
    let cfg = Config {
        theme: theme.into(),
        primary: "indigo".into(),
        mode,
    };
    build(&cfg, &everything()).unwrap().css
}

/// Les règles `sélecteur{déclarations}` de la feuille, blocs `@` ouverts ;
/// les variables `--x: valeur` lues au passage.
fn rules(css: &str) -> (Vec<(String, String)>, BTreeMap<String, String>) {
    let mut out = Vec::new();
    let mut vars = BTreeMap::new();
    let mut head = String::new();
    let mut chars = css.chars();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                let sel = head.trim().to_string();
                head.clear();
                if sel.starts_with('@') && !sel.starts_with("@font-face") && !sel.starts_with("@keyframes") {
                    // `@layer x{`, `@media ...{`, `@supports ...{` : on lit dedans.
                    continue;
                }
                let mut body = String::new();
                let mut depth = 1;
                for c in chars.by_ref() {
                    match c {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    body.push(c);
                }
                for d in body.split(';') {
                    if let Some((k, v)) = d.split_once(':')
                        && k.trim().starts_with("--")
                    {
                        vars.entry(k.trim().to_string()).or_insert_with(|| v.trim().to_string());
                    }
                }
                out.push((sel, body));
            }
            '}' => head.clear(),
            ';' if head.trim_start().starts_with('@') => head.clear(),
            _ => head.push(c),
        }
    }
    (out, vars)
}

/// Une valeur dont les `var(--x)` sont remplacées par leur définition.
fn resolved(value: &str, vars: &BTreeMap<String, String>) -> String {
    let mut v = value.to_string();
    for _ in 0..12 {
        let Some(at) = v.find("var(") else { break };
        let end = at + v[at..].find(')').unwrap();
        let name = v[at + 4..end].split(',').next().unwrap().trim().to_string();
        let val = vars.get(&name).cloned().unwrap_or_else(|| "UNDEFINED".into());
        v.replace_range(at..=end, &val);
    }
    v
}

fn decl<'a>(body: &'a str, prop: &str) -> Option<&'a str> {
    body.split(';')
        .filter_map(|d| d.split_once(':'))
        .filter(|(k, _)| k.trim() == prop)
        .map(|(_, v)| v.trim())
        .next_back()
}

/// Un contour visible : une largeur non nulle, un style, une couleur.
fn outline_shows(v: &str) -> bool {
    let words: Vec<&str> = v.split_whitespace().collect();
    let width = words
        .iter()
        .any(|w| w.ends_with("px") && w.trim_end_matches("px").parse::<f32>().is_ok_and(|n| n >= 1.0));
    let style = words
        .iter()
        .any(|w| matches!(*w, "solid" | "dashed" | "dotted" | "double"));
    let hidden = words
        .iter()
        .any(|w| matches!(*w, "none" | "transparent" | "unset" | "0" | "UNDEFINED"));
    width && style && !hidden
}

/// M6, M7 : chaque règle qui écrit le contour d'un élément au focus le rend
/// visible, ou pose une ombre ; la règle générale `:focus-visible` aussi.
#[test]
fn m6_m7_every_focus_rule_draws_a_visible_mark_in_every_theme() {
    for theme in THEMES {
        for mode in [Mode::Light, Mode::Dark] {
            let css = sheet(theme, mode);
            let (rules, vars) = rules(&css);
            let mut seen = 0;
            let mut base = false;
            // Le halo du thème (Lara, Material), posé par la règle générale
            // de la couche `base` : il vaut pour toute règle de focus qui
            // n'écrit pas elle-même `box-shadow`. (Qu'aucune autre règle du
            // composant ne le recouvre se juge dans le navigateur : test K1
            // de `scripts/browser/run.mjs`.)
            let halo = rules
                .iter()
                .find(|(s, _)| s == ":focus-visible")
                .and_then(|(_, b)| decl(b, "box-shadow"))
                .map(|s| resolved(s, &vars))
                .is_some_and(|s| s != "none" && !s.contains("UNDEFINED"));
            for (sel, body) in &rules {
                if !sel.contains(":focus") {
                    continue;
                }
                let Some(outline) = decl(body, "outline") else {
                    continue;
                };
                seen += 1;
                let outline = resolved(outline, &vars);
                let shadow = decl(body, "box-shadow").map(|s| resolved(s, &vars));
                let shadow_shows = shadow
                    .as_deref()
                    .is_some_and(|s| s != "none" && !s.contains("UNDEFINED"));
                assert!(
                    outline_shows(&outline) || shadow_shows || halo && shadow.is_none(),
                    "{theme} {mode:?}: `{sel}` shows no focus: outline `{outline}`, box-shadow `{shadow:?}`"
                );
                base |= sel == ":focus-visible";
            }
            assert!(base, "{theme} {mode:?}: no general `:focus-visible` rule");
            assert!(seen > 20, "{theme} {mode:?}: {seen} focus rules read");
        }
    }
}

/// M6 : les composants nommés par le rapport ont leur règle de focus.
#[test]
fn m6_m7_the_reported_components_have_a_focus_rule() {
    let css = sheet("material", Mode::Light);
    let (rules, _) = rules(&css);
    for needle in [
        ".ui-button:focus-visible",
        ".ui-togglebutton:has(>input:focus-visible)",
        ".ui-selectbutton>label:has(>input:focus-visible)",
        ".ui-scrolltop:focus-visible",
        ".ui-checkbox:focus-visible",
        ".ui-slider:focus-visible",
    ] {
        assert!(
            rules.iter().any(|(s, _)| s.replace(' ', "").contains(needle)),
            "no rule `{needle}`"
        );
    }
    // Le lien `scrolltop` laisse `box-shadow` au halo du thème.
    let (_, body) = rules.iter().find(|(s, _)| s == ".ui-scrolltop").unwrap();
    assert!(
        decl(body, "box-shadow").is_none() && decl(body, "filter").is_some(),
        "{body}"
    );
}

/// M9 : les composants qui portent un texte libre le coupent ; un groupe de
/// boutons passe à la ligne ; un tableau empilé tient ses deux colonnes.
#[test]
fn m9_long_data_wraps_inside_the_components() {
    let css = sheet("aura", Mode::Light);
    let (rules, _) = rules(&css);
    let has = |sel: &str, prop: &str, value: &str| {
        rules.iter().any(|(s, b)| {
            s.split(',')
                .any(|one| one.trim().replace(' ', "") == sel.replace(' ', ""))
                && decl(b, prop).is_some_and(|v| v.replace(' ', "") == value.replace(' ', ""))
        })
    };
    assert!(has("body", "overflow-wrap", "break-word"));
    for sel in [
        ".ui-chip",
        ".ui-tree",
        ".ui-timeline",
        ".ui-togglebutton",
        ".ui-selectbutton",
        ".ui-fieldset>legend",
        ".ui-panel>header",
        ".ui-toolbar",
        ".ui-buttongroup",
        ".ui-inputgroup",
        "div.ui-divider",
        ".ui-label",
    ] {
        assert!(has(sel, "overflow-wrap", "anywhere"), "{sel}");
    }
    assert!(has(".ui-buttongroup", "flex-wrap", "wrap"));
    // Un bouton ne rétrécit pas sous son texte, sauf si ce texte dépasse la
    // place.
    for sel in [
        ".ui-buttongroup .ui-button",
        ".ui-toolbar .ui-button",
        ".ui-selectbutton>label",
    ] {
        assert!(has(sel, "min-width", "fit-content"), "{sel}");
    }
    assert!(has(".ui-inputgroup>.ui-button", "min-width", "0"));
    assert!(has(".ui-tag", "overflow-wrap", "anywhere"));
    assert!(has(".ui-iftalabel>span", "text-overflow", "ellipsis"));
    assert!(has(
        ".ui-datatable-stack>tbody>tr>td[data-label]",
        "grid-template-columns",
        "40% minmax(0,1fr)"
    ));
    assert!(has(".ui-overlaybadge>.ui-badge", "text-overflow", "ellipsis"));
    assert!(has(".ui-floatlabel>span", "text-overflow", "ellipsis"));
}

/// m14 : le dégradé du repère d'une chronologie ne compte que des
/// longueurs (un `0` sans unité dans `calc()` l'annulait en Material).
#[test]
fn m14_the_timeline_marker_has_a_background_in_every_theme() {
    for theme in THEMES {
        let css = sheet(theme, Mode::Light);
        let (rules, vars) = rules(&css);
        let (_, body) = rules
            .iter()
            .find(|(s, _)| s.replace(' ', "") == ".ui-timeline>li::before")
            .unwrap();
        let bg = resolved(decl(body, "background").unwrap(), &vars);
        assert!(bg.starts_with("radial-gradient("), "{theme}: {bg}");
        assert!(
            !bg.contains("calc(0/") && !bg.contains("calc(0 /") && !bg.contains("UNDEFINED"),
            "{theme}: {bg}"
        );
    }
}

/// m23 : de droite à gauche, la flèche d'une liste déroulante change de
/// côté avec la marge qui lui est réservée.
#[test]
fn m23_the_select_arrow_follows_the_direction() {
    let css = sheet("aura", Mode::Light);
    let (rules, _) = rules(&css);
    let (_, body) = rules.iter().find(|(s, _)| s == ".ui-select:dir(rtl)").unwrap();
    let pos = decl(body, "background-position").unwrap();
    assert!(!pos.contains("100%"), "{pos}");
    // Un groupe de choix : la marge négative est en fin de libellé.
    assert!(rules.iter().any(
        |(s, b)| s.replace(' ', "") == ".ui-selectbutton>label:not(:last-of-type)"
            && decl(b, "margin-inline-end").is_some()
    ));
}

/// Les poids relevés avec la correction : la feuille de tous les composants.
#[test]
fn the_sheet_of_every_component_is_measured() {
    for theme in THEMES {
        let css = sheet(theme, Mode::Auto);
        let gz = lingot_ui::gzip::gzip(css.as_bytes()).len();
        println!("{theme}: {} B, {gz} B gzip", css.len());
        assert!(
            css.len() <= lingot_check::ir::UI_MAX_CSS_BYTES,
            "{theme}: {} B",
            css.len()
        );
        assert!(gz <= lingot_check::ir::UI_MAX_CSS_GZIP_BYTES, "{theme}: {gz} B gzip");
    }
}

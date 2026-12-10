//! Icônes d'ExhaustiveUI (tranche 2, 9 décembre 2026) : `<svg ui="icon
//! check">`. Le tracé est écrit dans la page à la compilation : aucune
//! requête, aucune police, seules les icônes employées sortent.
//!
//! Données : `data/icons.z`, produit par `scripts/import-icons.py` depuis
//! `packages/icons` d'ExhaustiveUI (MIT : e-xiste, OpenNG, PrimeTek). 278
//! icônes en deux styles (Round, Sharp), chacune en trait et en plein.
//! Compressées (131 Kio → 37 Kio dans le binaire), décompressées une fois, à
//! la première icône lue.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const DATA: &[u8] = include_bytes!("../data/icons.z");

/// Une icône : tracés sur une grille de 24 × 24.
#[derive(Debug)]
pub struct Icon {
    pub round: (String, Option<String>),
    pub sharp: (String, Option<String>),
}

#[derive(Debug, Default)]
struct Set {
    icons: BTreeMap<String, Icon>,
    /// Noms de la police OpenNG Icons qui ont changé : (nom, plein).
    renamed: BTreeMap<String, (String, bool)>,
    /// Logos de marques, non repris.
    removed: Vec<String>,
}

fn set() -> &'static Set {
    static SET: OnceLock<Set> = OnceLock::new();
    SET.get_or_init(|| {
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(DATA).unwrap_or_default();
        let text = String::from_utf8(raw).unwrap_or_default();
        let mut s = Set::default();
        for line in text.lines() {
            if let Some(b) = line.strip_prefix('!') {
                s.removed.push(b.to_string());
            } else if let Some(r) = line.strip_prefix('>') {
                let f: Vec<&str> = r.split('\t').collect();
                if let [old, new, solid] = f.as_slice() {
                    s.renamed.insert(old.to_string(), (new.to_string(), *solid == "1"));
                }
            } else {
                let f: Vec<&str> = line.split('\t').collect();
                if let [n, rs, rf, ss, sf] = f.as_slice() {
                    let opt = |d: &str| (!d.is_empty()).then(|| d.to_string());
                    s.icons.insert(
                        n.to_string(),
                        Icon {
                            round: (rs.to_string(), opt(rf)),
                            sharp: (ss.to_string(), opt(sf)),
                        },
                    );
                }
            }
        }
        s
    })
}

/// L'icône de ce nom.
pub fn get(name: &str) -> Option<&'static Icon> {
    set().icons.get(name)
}

/// Les noms des icônes, triés.
pub fn names() -> impl Iterator<Item = &'static str> {
    set().icons.keys().map(String::as_str)
}

/// Nombre d'icônes.
pub fn count() -> usize {
    set().icons.len()
}

/// La correction d'un nom inconnu : l'ancien nom d'OpenNG Icons (`pi-check`,
/// `heart-fill`), un logo de marque retiré, ou le nom le plus proche.
pub fn suggest(name: &str) -> String {
    let s = set();
    let bare = name.strip_prefix("pi-").unwrap_or(name);
    if bare != name && s.icons.contains_key(bare) {
        return format!("write the name without the font prefix: `ui=\"icon {bare}\"`");
    }
    if let Some((to, solid)) = s.renamed.get(bare) {
        return if *solid {
            format!("this icon is now `{to}` with the `solid` option: `ui=\"icon {to} solid\"`")
        } else {
            format!("this icon is now `{to}`: `ui=\"icon {to}\"`")
        };
    }
    if s.removed.iter().any(|b| b == bare) {
        return "brand logos are not provided: use the brand's own asset as an `<img>` in `static/`, with `alt`, `width` and `height`".into();
    }
    // Les noms courts d'autres jeux (`x`, `close`, `delete`) et leurs
    // équivalents ici.
    const OTHER: &[(&str, &str)] = &[
        ("x", "times"),
        ("close", "times"),
        ("delete", "trash"),
        ("remove", "trash"),
        ("edit", "pencil"),
        ("settings", "cog"),
        ("gear", "cog"),
        ("mail", "envelope"),
        ("email", "envelope"),
        ("menu", "bars"),
        ("hamburger", "bars"),
        ("person", "user"),
        ("account", "user"),
        ("notification", "bell"),
        ("notifications", "bell"),
        ("logout", "sign-out"),
        ("login", "sign-in"),
        ("add", "plus"),
        ("photo", "image"),
        ("picture", "image"),
        ("warning", "exclamation-triangle"),
        ("error", "times-circle"),
        ("success", "check-circle"),
        ("like", "heart"),
        ("chat", "comment"),
        ("reply", "reply"),
    ];
    if let Some((_, to)) = OTHER.iter().find(|o| o.0 == bare) {
        return format!("did you mean `{to}`? `ui=\"icon {to}\"`");
    }
    if let Some(n) = crate::components::closest(bare, names()) {
        return format!(
            "did you mean `{n}`? the {} icons are listed in the `icones` recipe",
            count()
        );
    }
    // Banc n° 1 : `message-circle` ne recevait aucun voisin. Toujours en
    // proposer : les icônes qui partagent un mot du nom (ou son équivalent
    // ici), puis les plus proches à la lettre.
    let near = neighbours(bare, OTHER);
    format!(
        "closest of the {} icons: {} (all names: `icones` recipe)",
        count(),
        near.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
    )
}

/// Cinq noms d'icônes au plus pour un nom inconnu, jamais aucun : ceux qui
/// partagent un mot (`message-circle` : `comment`, `circle`...), complétés
/// par les plus proches à la lettre.
fn neighbours(bare: &str, other: &[(&str, &'static str)]) -> Vec<&'static str> {
    const MAX: usize = 5;
    // Mots d'autres jeux d'icônes, en plus de `other`.
    const WORDS: &[(&str, &str)] = &[
        ("message", "comment"),
        ("messages", "comments"),
        ("bubble", "comment"),
        ("speech", "comment"),
        ("alert", "exclamation"),
        ("cross", "times"),
        ("cancel", "times"),
        ("tick", "check"),
        ("done", "check"),
        ("profile", "user"),
        ("people", "users"),
        ("group", "users"),
        ("garbage", "trash"),
        ("bin", "trash"),
        ("magnify", "search"),
        ("find", "search"),
        ("favorite", "star"),
        ("favourite", "star"),
        ("love", "heart"),
        ("clock", "clock"),
        ("time", "clock"),
        ("date", "calendar"),
        ("document", "file"),
        ("doc", "file"),
        ("directory", "folder"),
        ("house", "home"),
        ("link", "link"),
        ("url", "link"),
        ("config", "cog"),
        ("options", "sliders-h"),
        ("more", "ellipsis-h"),
        ("dots", "ellipsis-h"),
        ("up", "arrow-up"),
        ("down", "arrow-down"),
        ("back", "arrow-left"),
        ("forward", "arrow-right"),
        ("next", "arrow-right"),
        ("previous", "arrow-left"),
        ("round", "circle"),
    ];
    let lower = bare.to_ascii_lowercase();
    let mut out: Vec<&'static str> = Vec::new();
    let push = |n: &'static str, out: &mut Vec<&'static str>| {
        if out.len() < MAX && !out.contains(&n) {
            out.push(n);
        }
    };
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() >= 2 && w.len() <= 32)
        .take(6)
        .collect();
    // L'équivalent d'un mot, puis les icônes qui portent le mot lui-même.
    for w in &words {
        let to = other.iter().chain(WORDS).find(|o| o.0 == *w).map(|o| o.1);
        if let Some(n) = to.and_then(|to| names().find(|n| *n == to)) {
            push(n, &mut out);
        }
    }
    for w in &words {
        let mut with: Vec<&'static str> = names().filter(|n| n.split('-').any(|part| part == *w)).collect();
        with.sort_by_key(|n| n.len());
        for n in with.into_iter().take(2) {
            push(n, &mut out);
        }
    }
    // Les plus proches à la lettre, sans seuil.
    if out.len() < MAX && lower.chars().count() <= 64 {
        let mut by: Vec<(usize, &'static str)> = names().map(|n| (crate::components::distance(&lower, n), n)).collect();
        by.sort();
        for (_, n) in by {
            push(n, &mut out);
        }
    }
    for n in ["check", "times", "plus", "search", "user"] {
        if let Some(n) = names().find(|x| *x == n) {
            push(n, &mut out);
        }
    }
    out
}

/// Style, plein et épaisseur choisis par les options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub sharp: bool,
    pub solid: bool,
    /// 0 : léger, 1 : normal, 2 : gras.
    pub weight: u8,
}

impl Default for Look {
    /// Round, trait, épaisseur normale.
    fn default() -> Look {
        Look {
            sharp: false,
            solid: false,
            weight: 1,
        }
    }
}

/// Attributs de l'élément `<svg>` et son contenu, pour une icône connue.
pub fn render(icon: &Icon, look: Look) -> (Vec<(&'static str, String)>, String) {
    let (stroke, solid) = if look.sharp { &icon.sharp } else { &icon.round };
    // Épaisseurs d'ExhaustiveUI (`p-icon`) : léger, normal, gras.
    let widths: [&str; 3] = if look.sharp {
        ["1.25", "1.5", "2"]
    } else {
        ["1.25", "1.75", "2.25"]
    };
    let mut attrs: Vec<(&'static str, String)> = vec![
        ("viewBox", "0 0 24 24".into()),
        ("width", "1em".into()),
        ("height", "1em".into()),
    ];
    let d = match (look.solid, solid) {
        (true, Some(fill)) => {
            attrs.push(("fill", "currentColor".into()));
            fill
        }
        _ => {
            // Une icône linéaire n'a pas de plein : son trait, en gras.
            let w = if look.solid { 2 } else { look.weight as usize };
            attrs.push(("fill", "none".into()));
            attrs.push(("stroke", "currentColor".into()));
            attrs.push(("stroke-width", widths[w.min(2)].into()));
            if look.sharp {
                attrs.push(("stroke-linecap", "square".into()));
            } else {
                attrs.push(("stroke-linecap", "round".into()));
                attrs.push(("stroke-linejoin", "round".into()));
            }
            stroke
        }
    };
    attrs.push(("focusable", "false".into()));
    (attrs, format!("<path d=\"{d}\"/>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_both_styles() {
        assert_eq!(count(), 278);
        for n in names() {
            let i = get(n).unwrap();
            assert!(i.round.0.starts_with(['M', 'm']), "{n}");
            assert!(i.sharp.0.starts_with(['M', 'm']), "{n}");
            assert!(!i.round.0.contains(['"', '<', '&']), "{n}");
        }
    }

    #[test]
    fn a_stroke_icon_follows_its_style_and_weight() {
        let check = get("check").unwrap();
        let (a, path) = render(check, Look::default());
        assert!(path.starts_with("<path d=\"") && path.ends_with("\"/>"), "{path}");
        assert!(a.contains(&("stroke-width", "1.75".into())));
        assert!(a.contains(&("stroke-linecap", "round".into())));
        let (a, _) = render(
            check,
            Look {
                sharp: true,
                weight: 2,
                ..Look::default()
            },
        );
        assert!(a.contains(&("stroke-width", "2".into())));
        assert!(a.contains(&("stroke-linecap", "square".into())));
        // Une icône linéaire pleine : son trait en gras.
        let (a, _) = render(
            check,
            Look {
                solid: true,
                ..Look::default()
            },
        );
        assert!(a.contains(&("stroke-width", "2.25".into())));
        // Une icône à plein dessiné : rempli, sans trait.
        let (a, p) = render(
            get("heart").unwrap(),
            Look {
                solid: true,
                ..Look::default()
            },
        );
        assert!(a.contains(&("fill", "currentColor".into())));
        assert!(!a.iter().any(|x| x.0 == "stroke"));
        assert_ne!(p, render(get("heart").unwrap(), Look::default()).1);
    }

    #[test]
    fn unknown_names_get_a_correction() {
        assert!(suggest("chek").contains("`check`"), "{}", suggest("chek"));
        assert!(suggest("pi-check").contains("without the font prefix"));
        assert!(suggest("heart-fill").contains("`heart` with the `solid` option"));
        assert!(suggest("github").contains("brand logos"));
        assert!(suggest("close").contains("`times`"));
        assert!(suggest("zzzzzzzzzzzzzz").contains("278 icons"));
    }

    /// Banc n° 1 (10 décembre 2026) : `message-circle` n'avait aucun voisin
    /// proposé. Tout nom inconnu en reçoit, qui existent tous.
    #[test]
    fn an_unknown_name_always_gets_existing_neighbours() {
        let s = suggest("message-circle");
        assert!(s.contains("`comment`"), "{s}");
        for name in ["message-circle", "zzzzzzzzzzzzzz", "q", "log-out", "settings-2"] {
            let s = suggest(name);
            let named: Vec<&str> = s.split('`').skip(1).step_by(2).collect();
            let icons: Vec<&&str> = named.iter().filter(|n| get(n).is_some()).collect();
            assert!(!icons.is_empty(), "{name}: {s}");
        }
    }
}

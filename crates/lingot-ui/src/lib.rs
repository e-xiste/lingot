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
pub mod guide;
pub mod gzip;
pub mod icons;
pub mod markdown;
pub mod scripts;
pub mod sheet;
pub mod theme;
pub mod utilities;

/// Préfixe des classes des composants : réservé, jamais écrit à la main.
pub const CLASS_PREFIX: &str = "ui-";

/// Longueur au plus d'un nom recopié dans un message.
pub const SHOWN_MAX_CHARS: usize = 64;

/// Un nom écrit par l'auteur, tel qu'un message le recopie : coupé à
/// [`SHOWN_MAX_CHARS`] caractères (`…` à la coupe), caractères de contrôle
/// échappés (`\u{1b}`) pour qu'un terminal ne les interprète pas
/// (rapport n° 46, M1 et B5).
pub fn shown(s: &str) -> String {
    let mut out = String::new();
    for (n, c) in s.chars().enumerate() {
        if n == SHOWN_MAX_CHARS {
            out.push('…');
            break;
        }
        if c.is_control() {
            out.push_str(&format!("\\u{{{:x}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn names_are_clipped_and_controls_escaped() {
        assert_eq!(super::shown("p-4"), "p-4");
        assert_eq!(super::shown("\u{1b}]0;x\u{7}"), "\\u{1b}]0;x\\u{7}");
        let long = super::shown(&"q".repeat(20_000));
        assert_eq!(long.chars().count(), super::SHOWN_MAX_CHARS + 1);
        assert!(long.ends_with('…'));
    }
}

#[cfg(test)]
#[allow(dead_code)]
mod strip_guard;

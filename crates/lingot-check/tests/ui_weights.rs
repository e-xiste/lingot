//! Poids de la feuille de style, mesuré là où il compte (10 décembre 2026,
//! changement délibéré consigné dans `docs/08-decisions.md`).
//!
//! L'ancien contrôle (« tous les composants à la fois tiennent dans une
//! fraction du plafond par défaut ») mesurait une page qui n'existe pas et
//! cassait à chaque tranche de composants. Deux mesures le remplacent :
//! le coût de chaque composant pris seul, et le poids des vraies
//! applications du dépôt.

use lingot_ui::components::{COMPONENTS, Component};
use lingot_ui::sheet::{Config, Usage, build};
use lingot_ui::theme::Mode;
use std::path::Path;

/// Coût compressé admis pour un composant seul, toutes options comprises.
const COMPONENT_GZIP_MAX: usize = 1_200;

/// Les composants plus lourds, nommés un par un : en ajouter un est un choix
/// qui se voit à la relecture.
///
/// `scheduler` (12 décembre 2026) : trois vues, une grille au quart d'heure,
/// des événements côte à côte, six couleurs et le repli en liste sous
/// 40 rem, sans une ligne de JavaScript. Mesuré à 2 000 octets.
const HEAVY: [(&str, usize); 2] = [("button", 3_400), ("scheduler", 2_100)];

fn weigh(u: &Usage) -> (usize, usize) {
    let cfg = Config {
        theme: "aura".into(),
        primary: "indigo".into(),
        mode: Mode::Auto,
    };
    let s = build(&cfg, u).unwrap();
    (s.css.len(), lingot_ui::gzip::gzip(s.css.as_bytes()).len())
}

fn with(u: &mut Usage, c: &Component) {
    u.components.insert(c.name.to_string());
    u.classes.extend(c.base.iter().map(|s| s.to_string()));
    for (_, opts) in c.groups {
        u.classes.extend(opts.iter().map(|o| o.1.to_string()));
    }
    // Tranche 6 (12 décembre 2026) : les classes que le serveur écrit dans
    // un agenda comptent dans son poids, comme dans une vraie page.
    if c.name == "scheduler" {
        u.classes
            .extend(lingot_ui::components::SCHEDULER_CLASSES.iter().map(|s| s.to_string()));
    }
}

/// Un composant seul, avec toutes ses options, ajoute au plus
/// `COMPONENT_GZIP_MAX` octets compressés à la feuille vide : le poids se
/// paie à l'usage, et un composant qui enfle se voit ici, pas dans la somme.
#[test]
fn each_component_costs_little_on_its_own() {
    let empty = weigh(&Usage::default()).1;
    let mut over = Vec::new();
    for c in COMPONENTS {
        let mut u = Usage::default();
        with(&mut u, c);
        let cost = weigh(&u).1.saturating_sub(empty);
        let max = HEAVY.iter().find(|h| h.0 == c.name).map_or(COMPONENT_GZIP_MAX, |h| h.1);
        eprintln!("{:>5} B gzip  {}", cost, c.name);
        if cost > max {
            over.push(format!("{} costs {cost} B gzip, over {max}", c.name));
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}

/// Les vraies applications du dépôt tiennent dans le budget par défaut,
/// sans le relever : `lingot check` ne rend aucune erreur, et la feuille
/// servie est sous le plafond. La vitrine en fait partie : elle emploie
/// tous les composants sur de vraies pages.
#[test]
fn the_real_applications_fit_the_default_budget() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for app in [
        "examples/ui/app",
        "demo/fil/app",
        "demo/notes/app",
        "demo/reservations/app",
    ] {
        let dir = root.join(app);
        let toml = std::fs::read_to_string(dir.join("lingot.toml")).unwrap();
        assert!(!toml.contains("max_css"), "{app} raises its stylesheet budget");
        let checked = lingot_check::check_dir(&dir).unwrap();
        assert!(checked.errors.is_empty(), "{app}: {:?}", checked.errors);
        let program = checked.program.unwrap();
        let sheet = program.stylesheet.as_ref().unwrap();
        eprintln!("{app}: {} B, {} B gzip", sheet.css.len(), sheet.gzip.len());
        assert!(sheet.css.len() <= lingot_check::ir::UI_MAX_CSS_BYTES, "{app}");
        assert!(sheet.gzip.len() <= lingot_check::ir::UI_MAX_CSS_GZIP_BYTES, "{app}");
    }
}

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
///
/// Rapport n° 65 (12 décembre 2026), changement délibéré : 2 100 → 2 150.
/// « +N » se lit en entier dans un couloir de 19 px (35 octets), après
/// 17 octets gagnés sur les sélecteurs de l'en-tête. Mesuré à 2 116.
///
/// `chart` (14 décembre 2026), changement délibéré : six types de graphique
/// (barres, barres horizontales, courbes, aires, camembert et anneau,
/// sparkline), huit couleurs de série en clair et en sombre, huit traits,
/// la légende, la table des données, quatre paliers de libellés par requête
/// de conteneur, l'impression, sans une ligne de JavaScript. Une page ne
/// reçoit que les règles des types qu'elle emploie ; ce plafond mesure les
/// six à la fois. Mesuré à 1 273.
const HEAVY: [(&str, usize); 3] = [("button", 3_400), ("scheduler", 2_150), ("chart", 1_400)];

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
    // Graphiques (14 décembre 2026) : de même, les classes que le serveur
    // écrit, pour tous les types à la fois.
    if c.name == "chart" {
        let written: Vec<String> = [
            &["ui-chart-sparkline"][..],
            &["ui-chart-pie"],
            &["ui-chart-horizontal"],
            &["ui-chart-area"],
        ]
        .iter()
        .flat_map(|k| lingot_ui::components::chart_classes(k))
        .map(|s| s.to_string())
        .collect();
        u.classes.extend(written);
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
/// servie est sous le plafond.
///
/// Rapport n° 64 (12 décembre 2026), changement délibéré : la vitrine n'en
/// fait plus partie. Elle emploie tous les composants à la fois, ce
/// qu'aucune application ne fait, et sa feuille était à 357 octets du
/// plafond ; elle déclare son budget dans son `lingot.toml`, et tient
/// dedans avec une marge qui se lit ici.
#[test]
fn the_real_applications_fit_the_default_budget() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for app in ["demo/fil/app", "demo/notes/app", "demo/reservations/app"] {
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

/// La vitrine déclare son budget et n'est pas à son bord : un dixième de
/// marge au moins, pour qu'une tranche de composants ne la casse pas.
#[test]
fn the_showcase_declares_its_budget_and_keeps_a_margin() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/ui/app");
    let toml = std::fs::read_to_string(dir.join("lingot.toml")).unwrap();
    assert!(
        toml.contains("max_css_gzip_bytes"),
        "the showcase declares its stylesheet budget"
    );
    let checked = lingot_check::check_dir(&dir).unwrap();
    assert!(checked.errors.is_empty(), "{:?}", checked.errors);
    let program = checked.program.unwrap();
    let sheet = program.stylesheet.as_ref().unwrap();
    let (raw, zipped) = (
        program.config.ui.as_ref().unwrap().max_css_bytes,
        program.config.ui.as_ref().unwrap().max_css_gzip_bytes,
    );
    eprintln!(
        "examples/ui/app: {} B of {raw}, {} B gzip of {zipped}",
        sheet.css.len(),
        sheet.gzip.len()
    );
    assert!(sheet.css.len() * 10 <= raw * 9, "{} B of {raw}", sheet.css.len());
    assert!(
        sheet.gzip.len() * 10 <= zipped * 9,
        "{} B gzip of {zipped}",
        sheet.gzip.len()
    );
}

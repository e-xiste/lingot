//! Les scripts que Lingot sert lui-même (une application n'en écrit aucun).
//!
//! - `lingot-live` (6 décembre 2026) : la mise à jour en direct des zones
//!   `lingot-live`, servi sous `/_lingot/live.js`.
//! - Les modules des composants (9 décembre 2026) : un fichier par
//!   composant, servi sous `/_lingot/ui/<nom>.<empreinte>.js`, chargé par
//!   `<script type="module">` sur les seules pages qui emploient le
//!   composant. Chaque composant marche sans son module (amélioration
//!   progressive).

/// Script de la mise à jour en direct.
pub const LIVE: &str = include_str!("../data/js/live.js");

/// Un module de composant.
pub struct Module {
    /// Nom du fichier servi, sans empreinte : `combobox`.
    pub name: &'static str,
    /// Classe `ui-*` qui l'appelle : posée par une option d'un composant.
    pub class: &'static str,
    /// Classes que le module crée dans la page : la feuille les garde.
    pub classes: &'static [&'static str],
    pub js: &'static str,
}

/// Les modules, dans l'ordre où une page les charge.
pub const MODULES: &[Module] = &[
    Module {
        name: "combobox",
        class: "ui-select-filter",
        classes: &[
            "ui-combobox",
            "ui-combobox-fluid",
            "ui-combobox-input",
            "ui-combobox-list",
            "ui-combobox-option",
            "ui-combobox-group",
            "ui-combobox-more",
            "ui-combobox-chosen",
            "ui-inputtext",
            "ui-inputtext-sm",
            "ui-inputtext-lg",
            "ui-inputtext-fluid",
        ],
        js: include_str!("../data/js/combobox.js"),
    },
    Module {
        // Tranche 3 (9 décembre 2026) : calendrier surgissant d'un
        // `<input type="date">` (`ui="input calendar"`), inactif au doigt
        // (`pointer: coarse`) où le sélecteur natif reste.
        name: "datepicker",
        class: "ui-datepicker",
        classes: &[
            "ui-datepicker-wrap",
            "ui-datepicker-fluid",
            "ui-datepicker-button",
            "ui-datepicker-panel",
            "ui-datepicker-up",
            "ui-datepicker-end",
            "ui-datepicker-fixed",
            "ui-datepicker-header",
            "ui-datepicker-title",
            "ui-datepicker-nav",
            "ui-datepicker-prev",
            "ui-datepicker-next",
            "ui-datepicker-year",
            "ui-datepicker-grid",
            "ui-datepicker-footer",
            "ui-datepicker-today",
        ],
        js: include_str!("../data/js/datepicker.js"),
    },
    Module {
        // Tranche 4 (9 décembre 2026) : Échap cache l'infobulle montrée
        // (WCAG 1.4.13). Sans le module, elle se montre et se cache en CSS.
        name: "tooltip",
        class: "ui-tooltip",
        classes: &["ui-tooltip-off"],
        js: include_str!("../data/js/tooltip.js"),
    },
    Module {
        // Tranche 4 : une notification présente au chargement est annoncée
        // aux lecteurs d'écran (une région `status` n'annonce que ce qui
        // change).
        name: "toast",
        class: "ui-toast",
        classes: &["ui-toast-announce"],
        js: include_str!("../data/js/toast.js"),
    },
    Module {
        // Interface riche, tranche 1 (9 décembre 2026) : `ui="form"`, envoi
        // sans rechargement, validation à la sortie des champs, sauvegarde
        // automatique (`autosave`). Sans le module, le formulaire se poste.
        name: "form",
        class: "ui-form",
        // Rapport n° 54, m10 : la saisie gardée après un conflit.
        classes: &[
            "ui-form-status",
            "ui-form-alert",
            "ui-toast-announce",
            "ui-invalid",
            "ui-form-kept",
            "ui-textarea",
            "ui-textarea-fluid",
        ],
        js: include_str!("../data/js/form.js"),
    },
    Module {
        // Interface riche, tranche 2 (10 décembre 2026) : `ui="datatable
        // editable"`, grille au clavier façon tableur ; chaque cellule
        // éditable est un `ui="form"`. Sans le module, des formulaires.
        name: "datatable",
        class: "ui-datatable-editable",
        classes: &["ui-datatable-editing", "ui-form-status", "ui-form-alert"],
        js: include_str!("../data/js/datatable.js"),
    },
    Module {
        // Interface riche, tranche 2 : `ui="textarea markdown"`, barre
        // d'outils et aperçu rendu par le serveur. Sans le module, le champ.
        name: "markdown",
        class: "ui-textarea-markdown",
        classes: &[
            "ui-markdown-toolbar",
            "ui-markdown-tool",
            "ui-markdown-preview-tool",
            "ui-markdown-preview",
            "markdown",
            "ui-icon",
            "ui-textarea",
        ],
        js: include_str!("../data/js/markdown.js"),
    },
    Module {
        // Interface riche, tranche 3 (10 décembre 2026) : `ui="multiselect"`
        // (étiquettes retirables et filtre sur un `<select multiple>`) et
        // `ui="reference <vue>"` (une ligne trouvée par une vue de
        // recherche, interrogée à la frappe). Sans le module, le `<select>`.
        name: "picker",
        class: "ui-picker",
        classes: &[
            "ui-picker-box",
            "ui-picker-fluid",
            "ui-picker-chips",
            "ui-picker-chip",
            "ui-picker-remove",
            "ui-picker-input",
            "ui-picker-list",
            "ui-picker-option",
            "ui-picker-active",
            "ui-picker-status",
            "ui-inputtext",
            "ui-inputtext-sm",
            "ui-inputtext-lg",
            "ui-inputtext-fluid",
            "ui-variant-filled",
            "ui-invalid",
        ],
        js: include_str!("../data/js/picker.js"),
    },
];

/// Le module qu'appelle une classe de composant.
pub fn for_class(class: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.class == class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_stay_small_and_safe() {
        for m in MODULES {
            // Pas d'`eval`, pas de code en chaîne, pas de style en ligne :
            // la politique `script-src 'self'` des pages, sans
            // `'unsafe-eval'` ni `'unsafe-inline'`, le refuserait.
            for bad in [
                "eval(",
                "new Function",
                "setAttribute(\"style\"",
                "innerHTML",
                ".style.",
                "import(",
            ] {
                assert!(!m.js.contains(bad), "{}: {bad}", m.name);
            }
            // Rapport n° 47 (9 décembre 2026), changement délibéré : 8 000
            // et 3 000 octets → 14 000 et 5 000. La liste filtrée valide
            // maintenant Tab et la sortie du champ, tient `required`, suit le
            // retour arrière, borne son rendu (5 000 options) et nomme ses
            // groupes ; avec `lingot-live`, une page reste sous le budget par
            // défaut (24 000 et 8 000).
            assert!(m.js.len() < 14_000, "{}: {} bytes", m.name, m.js.len());
            let gz = crate::gzip::gzip(m.js.as_bytes());
            assert!(gz.len() < 5_000, "{}: {} bytes gzip", m.name, gz.len());
            assert!(m.class.starts_with("ui-"));
        }
        assert_eq!(for_class("ui-select-filter").map(|m| m.name), Some("combobox"));
        assert_eq!(for_class("ui-datepicker").map(|m| m.name), Some("datepicker"));
        assert_eq!(for_class("ui-tooltip").map(|m| m.name), Some("tooltip"));
        assert_eq!(for_class("ui-toast").map(|m| m.name), Some("toast"));
        assert_eq!(for_class("ui-form").map(|m| m.name), Some("form"));
        assert_eq!(for_class("ui-datatable-editable").map(|m| m.name), Some("datatable"));
        assert_eq!(for_class("ui-textarea-markdown").map(|m| m.name), Some("markdown"));
        assert_eq!(for_class("ui-picker").map(|m| m.name), Some("picker"));
        // Interface riche, tranche 3 : un seul module pour les deux
        // sélecteurs, du poids de la liste filtrée (14 000 octets, 4 700
        // compressés au plus).
        let m = MODULES.iter().find(|m| m.name == "picker").unwrap();
        assert!(m.js.len() < 14_000, "picker: {} bytes", m.js.len());
        assert!(crate::gzip::gzip(m.js.as_bytes()).len() < 4_700, "picker gzip");
        // Interface riche, tranche 2 : les deux modules restent petits ; une
        // page qui a aussi le formulaire et la mise à jour en direct tient
        // sous 24 000 octets.
        for name in ["datatable", "markdown"] {
            let m = MODULES.iter().find(|m| m.name == name).unwrap();
            assert!(m.js.len() < 7_000, "{name}: {} bytes", m.js.len());
            let gz = crate::gzip::gzip(m.js.as_bytes());
            assert!(gz.len() < 3_000, "{name}: {} bytes gzip", gz.len());
        }
        // Les modules d'accessibilité restent minuscules : ils partent sur
        // des pages qui n'avaient pas de JavaScript.
        for name in ["tooltip", "toast"] {
            let m = MODULES.iter().find(|m| m.name == name).unwrap();
            assert!(m.js.len() < 2_000, "{name}: {} bytes", m.js.len());
        }
    }
}

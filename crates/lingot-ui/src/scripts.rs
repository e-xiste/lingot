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
pub const LIVE: &str = include_str!(concat!(env!("OUT_DIR"), "/js/live.js"));

/// Chargeur des modules client d'une application (10 décembre 2026) : servi
/// aux pages qui portent un hôte `lingot-module`. Il importe le module de
/// l'application et lui passe l'hôte, les données et l'interface `lingot`.
pub const CLIENT: &str = include_str!(concat!(env!("OUT_DIR"), "/js/client.js"));

/// Envoi direct d'un fichier au seau (refonte du stockage, 10 décembre
/// 2026) : servi aux pages qui portent un formulaire à fichier, quand
/// `[storage]` déclare un seau. Le fichier part vers le seau par une
/// adresse signée ; le formulaire ne porte plus qu'un jeton. Sans ce
/// module, ou si l'envoi direct échoue, le formulaire part comme avant.
pub const UPLOAD: &str = include_str!(concat!(env!("OUT_DIR"), "/js/upload.js"));

/// Une bibliothèque éprouvée embarquée telle que publiée (10 décembre
/// 2026), servie avant le module qui l'emploie, aux seules pages qui ont ce
/// composant.
pub struct Library {
    /// Nom du fichier servi, sans empreinte : `leaflet`.
    pub name: &'static str,
    pub version: &'static str,
    pub license: &'static str,
    /// Le module (`Module::name`) qui s'appuie sur elle.
    pub module: &'static str,
    pub js: &'static str,
}

/// Leaflet 1.9.4 (BSD-2-Clause), `dist/leaflet.js` du paquet npm, octet pour
/// octet (intégrité du paquet vérifiée à l'import, `docs/08-decisions.md`).
pub const LIBRARIES: &[Library] = &[Library {
    name: "leaflet",
    version: "1.9.4",
    license: "BSD-2-Clause",
    module: "map",
    js: include_str!("../data/vendor/leaflet-1.9.4.js"),
}];

/// La bibliothèque sur laquelle s'appuie un module.
pub fn library_of(module: &str) -> Option<&'static Library> {
    LIBRARIES.iter().find(|l| l.module == module)
}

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
        js: include_str!(concat!(env!("OUT_DIR"), "/js/combobox.js")),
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
        js: include_str!(concat!(env!("OUT_DIR"), "/js/datepicker.js")),
    },
    Module {
        // Tranche 4 (9 décembre 2026) : Échap cache l'infobulle montrée
        // (WCAG 1.4.13). Sans le module, elle se montre et se cache en CSS.
        name: "tooltip",
        class: "ui-tooltip",
        classes: &["ui-tooltip-off"],
        js: include_str!(concat!(env!("OUT_DIR"), "/js/tooltip.js")),
    },
    Module {
        // Tranche 4 : une notification présente au chargement est annoncée
        // aux lecteurs d'écran (une région `status` n'annonce que ce qui
        // change).
        name: "toast",
        class: "ui-toast",
        classes: &["ui-toast-announce"],
        js: include_str!(concat!(env!("OUT_DIR"), "/js/toast.js")),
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
        js: include_str!(concat!(env!("OUT_DIR"), "/js/form.js")),
    },
    Module {
        // Interface riche, tranche 2 (10 décembre 2026) : `ui="datatable
        // editable"`, grille au clavier façon tableur ; chaque cellule
        // éditable est un `ui="form"`. Sans le module, des formulaires.
        name: "datatable",
        class: "ui-datatable-editable",
        classes: &["ui-datatable-editing", "ui-form-status", "ui-form-alert"],
        js: include_str!(concat!(env!("OUT_DIR"), "/js/datatable.js")),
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
        js: include_str!(concat!(env!("OUT_DIR"), "/js/markdown.js")),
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
        js: include_str!(concat!(env!("OUT_DIR"), "/js/picker.js")),
    },
    Module {
        // Carte (10 décembre 2026) : `ui="map"`, appuyé sur Leaflet
        // (`LIBRARIES`), servi avant lui. Sans le module, la liste des lieux.
        name: "map",
        class: "ui-map",
        classes: &[
            "ui-map-viewport",
            "ui-map-status",
            "ui-map-marker",
            "ui-map-marker-active",
            "ui-map-pin",
            "ui-map-popup",
            "ui-map-current",
            "leaflet-attribution-flag",
            "leaflet-bar",
            "leaflet-bottom",
            "leaflet-container",
            "leaflet-control",
            "leaflet-control-attribution",
            "leaflet-crosshair",
            "leaflet-disabled",
            "leaflet-dragging",
            "leaflet-fade-anim",
            "leaflet-grab",
            "leaflet-image-layer",
            "leaflet-interactive",
            "leaflet-layer",
            "leaflet-left",
            "leaflet-map-pane",
            "leaflet-marker-draggable",
            "leaflet-marker-icon",
            "leaflet-marker-pane",
            "leaflet-marker-shadow",
            "leaflet-overlay-pane",
            "leaflet-pan-anim",
            "leaflet-pane",
            "leaflet-popup",
            "leaflet-popup-close-button",
            "leaflet-popup-content",
            "leaflet-popup-content-wrapper",
            "leaflet-popup-pane",
            "leaflet-popup-scrolled",
            "leaflet-popup-tip",
            "leaflet-popup-tip-container",
            "leaflet-right",
            "leaflet-safari",
            "leaflet-shadow-pane",
            "leaflet-tile",
            "leaflet-tile-container",
            "leaflet-tile-loaded",
            "leaflet-tile-pane",
            "leaflet-top",
            "leaflet-touch-drag",
            "leaflet-touch-zoom",
            "leaflet-zoom-anim",
            "leaflet-zoom-animated",
            "leaflet-zoom-box",
            "leaflet-zoom-hide",
        ],
        js: include_str!(concat!(env!("OUT_DIR"), "/js/map.js")),
    },
    Module {
        // Tranche 6 (12 décembre 2026) : `ui="password"`, bouton
        // afficher/masquer et, avec `meter`, barre de force. Sans le
        // module, le champ natif.
        name: "password",
        class: "ui-password",
        classes: &[
            "ui-password-wrap",
            "ui-password-fluid",
            "ui-password-toggle",
            "ui-password-strength",
            "ui-password-weak",
            "ui-password-medium",
            "ui-password-strong",
            "ui-password-status",
        ],
        js: include_str!(concat!(env!("OUT_DIR"), "/js/password.js")),
    },
    Module {
        // Tranche 6 : `ui="inputotp"`, une case par caractère au-dessus
        // d'un seul champ. Sans le module, ce champ, espacé.
        name: "inputotp",
        class: "ui-inputotp",
        classes: &[
            "ui-inputotp-wrap",
            "ui-inputotp-slot",
            "ui-inputotp-active",
            "ui-inputotp-sm",
            "ui-inputotp-lg",
            "ui-inputotp-filled",
        ],
        js: include_str!(concat!(env!("OUT_DIR"), "/js/inputotp.js")),
    },
];

/// Le module qu'appelle une classe de composant.
pub fn for_class(class: &str) -> Option<&'static Module> {
    MODULES.iter().find(|m| m.class == class)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Empreinte FNV-1a de `dist/leaflet.js` de Leaflet 1.9.4.
    const LEAFLET_FNV1A: u64 = 0x8643_5ea0_6182_b76d;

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
            // Rapport n° 62 (11 décembre 2026), changement délibéré : 14 000
            // → 15 000 octets (le plafond compressé reste à 5 000). Le
            // module `form` ne renvoie plus un formulaire dont la requête est
            // partie (M1) : il relit les zones, dit l'échec, et annonce le
            // bouton réécrit après un succès (m4) ; 14 625 octets, environ 4 660
            // compressés. La page la plus lourde des démonstrations reste à
            // 21 043 octets, sous le budget par défaut (24 000).
            assert!(m.js.len() < 15_000, "{}: {} bytes", m.name, m.js.len());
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
        assert_eq!(for_class("ui-map").map(|m| m.name), Some("map"));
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

    /// Carte (10 décembre 2026) : Leaflet est embarqué tel que publié ; le
    /// chargeur des modules client et le module de la carte restent petits
    /// et sans `eval`.
    #[test]
    fn the_embedded_library_is_the_published_file() {
        let l = library_of("map").unwrap();
        assert_eq!((l.name, l.version, l.license), ("leaflet", "1.9.4", "BSD-2-Clause"));
        // `dist/leaflet.js` de leaflet-1.9.4.tgz (sha512 du paquet :
        // nxS1ynzJOmOlHp+iL3FyWqK89GtNL8U8rvlMOsQdTTssxZwCXh8N2NB3GDQOL+YR3XnWyZAxwQixURb+FA74PA==).
        assert_eq!(l.js.len(), 147_552);
        assert_eq!(crate::sheet::fnv1a(l.js.as_bytes()), LEAFLET_FNV1A);
        assert!(l.js.contains("version=\"1.9.4\""));
        assert!(!l.js.contains("eval(") && !l.js.contains("new Function"));
        assert!(library_of("form").is_none());
    }

    /// Envoi direct au seau (refonte du stockage) : le module reste petit,
    /// n'évalue rien, n'écrit ni HTML ni style, et rend la main au
    /// formulaire ordinaire dans tous les cas.
    #[test]
    fn the_upload_module_is_small_and_safe() {
        for bad in [
            "eval(",
            "new Function",
            "innerHTML",
            ".style.",
            "setAttribute(\"style\"",
        ] {
            assert!(!UPLOAD.contains(bad), "{bad}");
        }
        assert!(UPLOAD.len() < 3_000, "{} bytes", UPLOAD.len());
        assert!(crate::gzip::gzip(UPLOAD.as_bytes()).len() < 1_300);
        for part in [
            "X-Lingot-Upload",
            "_upload_size",
            "application/octet-stream",
            "requestSubmit",
            "<progress>",
        ] {
            let needle = if part == "<progress>" { "\"progress\"" } else { part };
            assert!(UPLOAD.contains(needle), "{part}");
        }
    }

    #[test]
    fn the_client_loader_is_small_and_safe() {
        for bad in [
            "eval(",
            "new Function",
            "innerHTML",
            ".style.",
            "setAttribute(\"style\"",
        ] {
            assert!(!CLIENT.contains(bad), "{bad}");
        }
        assert!(CLIENT.len() < 2_500, "{} bytes", CLIENT.len());
        assert!(crate::gzip::gzip(CLIENT.as_bytes()).len() < 1_100);
        // L'interface : l'hôte, les données, `read`, `act`, et le rappel du
        // direct.
        for part in ["m.default(host, data(host), lingot)", "read:", "act:", "lingot:live"] {
            assert!(CLIENT.contains(part), "{part}");
        }
    }
}

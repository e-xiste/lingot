//! Les composants : `ui="<composant> <option>..."` sur un élément HTML natif.
//!
//! Chaque composant nomme les éléments qui le portent et ses options,
//! rangées par groupes exclusifs (une gravité, une variante, une taille).
//! Une option inconnue, deux options d'un même groupe, un élément qui ne
//! convient pas : erreur, avec la correction la plus proche. La sortie est
//! une liste de classes `ui-*`, celles du CSS d'ExhaustiveUI.

/// Un groupe d'options exclusives : (option, classe).
type Group = &'static [(&'static str, &'static str)];

/// Un composant.
pub struct Component {
    pub name: &'static str,
    /// Éléments admis ; pour `input`, les `type` admis à part.
    pub elements: &'static [&'static str],
    /// `type` admis d'un `<input>` (`""` : sans `type`, champ texte).
    pub input_types: &'static [&'static str],
    /// Classes toujours posées.
    pub base: &'static [&'static str],
    /// (nom du groupe, options).
    pub groups: &'static [(&'static str, Group)],
    /// Un champ de formulaire : il lui faut un libellé, et il porte
    /// `aria-invalid` quand l'envoi échoue sur lui.
    pub control: bool,
    /// Ce qu'il fait, pour la documentation et les messages.
    pub about: &'static str,
}

const SEVERITY_BUTTON: Group = &[
    ("secondary", "ui-button-secondary"),
    ("success", "ui-button-success"),
    ("info", "ui-button-info"),
    ("warn", "ui-button-warn"),
    ("help", "ui-button-help"),
    ("danger", "ui-button-danger"),
    ("contrast", "ui-button-contrast"),
];
const TEXT_TYPES: &[&str] = &[
    "",
    "text",
    "email",
    "password",
    "search",
    "url",
    "tel",
    "number",
    "date",
    "time",
    "datetime-local",
    "month",
    "week",
];

/// Les composants de cette tranche.
pub const COMPONENTS: &[Component] = &[
    Component {
        name: "button",
        elements: &["button", "a"],
        input_types: &[],
        base: &["ui-button"],
        groups: &[
            ("severity", SEVERITY_BUTTON),
            (
                "variant",
                &[
                    ("outlined", "ui-button-outlined"),
                    ("text", "ui-button-text"),
                    ("link", "ui-button-link"),
                ],
            ),
            ("size", &[("small", "ui-button-sm"), ("large", "ui-button-lg")]),
            ("rounded", &[("rounded", "ui-button-rounded")]),
            ("raised", &[("raised", "ui-button-raised")]),
            ("fluid", &[("fluid", "ui-button-fluid")]),
        ],
        control: false,
        about: "button or link styled as a button",
    },
    Component {
        name: "input",
        elements: &["input"],
        input_types: TEXT_TYPES,
        base: &["ui-inputtext"],
        groups: &[
            ("size", &[("small", "ui-inputtext-sm"), ("large", "ui-inputtext-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
            ("fluid", &[("fluid", "ui-inputtext-fluid")]),
            // Tranche 3 (9 décembre 2026) : calendrier surgissant sur un
            // `<input type="date">`, module servi par Lingot.
            ("calendar", &[("calendar", "ui-datepicker")]),
        ],
        control: true,
        about: "text field; `calendar` on `type=\"date\"` adds a pop-up calendar, the native field working without it",
    },
    Component {
        name: "textarea",
        elements: &["textarea"],
        input_types: &[],
        base: &["ui-textarea"],
        groups: &[
            ("size", &[("small", "ui-textarea-sm"), ("large", "ui-textarea-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
            ("fluid", &[("fluid", "ui-textarea-fluid")]),
            // Interface riche, tranche 2 (10 décembre 2026) : texte riche en
            // Markdown restreint, barre d'outils et aperçu rendu par le
            // serveur ; module servi par Lingot.
            ("markdown", &[("markdown", "ui-textarea-markdown")]),
        ],
        control: true,
        about: "multi-line text field; `markdown` adds a formatting toolbar and a preview for text stored in Markdown, shown by `{{markdown x}}` (a JavaScript module served by Lingot, the field working without it)",
    },
    Component {
        name: "select",
        elements: &["select"],
        input_types: &[],
        base: &["ui-select"],
        groups: &[
            ("size", &[("small", "ui-select-sm"), ("large", "ui-select-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
            ("fluid", &[("fluid", "ui-select-fluid")]),
            ("filter", &[("filter", "ui-select-filter")]),
        ],
        control: true,
        about: "drop-down list (native `<select>`); `filter` adds a search box with a filtered list (a JavaScript module served by Lingot, the `<select>` works without it)",
    },
    // Interface riche, tranche 3 (10 décembre 2026) : les sélecteurs. Deux
    // composants plutôt que deux options de `select` : chacun a sa forme
    // (`multiple`, une vue), ses textes et ce que l'action reçoit. Un seul
    // module, `picker`, appelé par `ui-picker`.
    Component {
        name: "multiselect",
        elements: &["select"],
        input_types: &[],
        base: &["ui-select", "ui-picker", "ui-multiselect"],
        groups: &[
            ("size", &[("small", "ui-select-sm"), ("large", "ui-select-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
            ("fluid", &[("fluid", "ui-select-fluid")]),
        ],
        control: true,
        about: "several options of the page (`<select multiple>`) as removable chips over a filter; without JavaScript, the native list",
    },
    Component {
        name: "reference",
        elements: &["select"],
        input_types: &[],
        base: &["ui-select", "ui-picker", "ui-reference"],
        groups: &[
            ("size", &[("small", "ui-select-sm"), ("large", "ui-select-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
            ("fluid", &[("fluid", "ui-select-fluid")]),
        ],
        control: true,
        about: "a row of another table found by a search view as you type: sends its `id`, shows its label",
    },
    Component {
        name: "checkbox",
        elements: &["input"],
        input_types: &["checkbox"],
        base: &["ui-checkbox"],
        groups: &[
            ("size", &[("small", "ui-checkbox-sm"), ("large", "ui-checkbox-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
        ],
        control: true,
        about: "check box",
    },
    Component {
        name: "radio",
        elements: &["input"],
        input_types: &["radio"],
        base: &["ui-radiobutton"],
        groups: &[
            (
                "size",
                &[("small", "ui-radiobutton-sm"), ("large", "ui-radiobutton-lg")],
            ),
            ("filled", &[("filled", "ui-variant-filled")]),
        ],
        control: true,
        about: "radio button",
    },
    Component {
        name: "switch",
        elements: &["input"],
        input_types: &["checkbox"],
        base: &["ui-toggleswitch"],
        groups: &[],
        control: true,
        about: "on/off switch (a check box with `role=\"switch\"`)",
    },
    Component {
        name: "file",
        elements: &["input"],
        input_types: &["file"],
        base: &["ui-file"],
        groups: &[("fluid", &[("fluid", "ui-file-fluid")])],
        control: true,
        about: "file field (native `<input type=\"file\">`): it can carry a `ui=\"error\"` message",
    },
    Component {
        name: "label",
        elements: &["label"],
        input_types: &[],
        base: &["ui-label"],
        groups: &[],
        control: false,
        about: "label of a field; wrap the field in it, or name it with `for`",
    },
    Component {
        name: "error",
        elements: &["small", "p", "span", "div"],
        input_types: &[],
        base: &["ui-error"],
        groups: &[],
        control: false,
        about: "error message of the field before it, shown when the form fails on that field",
    },
    // Interface riche, tranche 1 (9 décembre 2026) : un formulaire
    // `lingot-action` envoyé sans rechargement, validé à la sortie de chaque
    // champ ; `autosave` l'enregistre seul. Module servi par Lingot ; sans
    // lui, le formulaire se poste comme les autres.
    Component {
        name: "form",
        elements: &["form"],
        input_types: &[],
        base: &["ui-form"],
        groups: &[("autosave", &[("autosave", "ui-form-autosave")])],
        control: false,
        about: "a `lingot-action` form sent without reloading the page, its fields checked when left; `autosave` saves it after a pause in typing (a JavaScript module served by Lingot, the form posting as usual without it)",
    },
    Component {
        name: "message",
        elements: &["div", "p", "section", "aside"],
        input_types: &[],
        base: &["ui-message"],
        groups: &[
            (
                "severity",
                &[
                    ("success", "ui-message-success"),
                    ("warn", "ui-message-warn"),
                    ("error", "ui-message-error"),
                    ("secondary", "ui-message-secondary"),
                    ("contrast", "ui-message-contrast"),
                ],
            ),
            (
                "variant",
                &[("outlined", "ui-message-outlined"), ("simple", "ui-message-simple")],
            ),
            ("size", &[("small", "ui-message-sm"), ("large", "ui-message-lg")]),
        ],
        control: false,
        about: "message or alert (info unless a severity is given)",
    },
    Component {
        name: "card",
        elements: &["div", "article", "section", "aside", "li"],
        input_types: &[],
        base: &["ui-card"],
        groups: &[],
        control: false,
        about: "card: a raised surface with padding",
    },
    Component {
        name: "tag",
        elements: &["span", "a"],
        input_types: &[],
        base: &["ui-tag"],
        groups: &[
            (
                "severity",
                &[
                    ("secondary", "ui-tag-secondary"),
                    ("success", "ui-tag-success"),
                    ("info", "ui-tag-info"),
                    ("warn", "ui-tag-warn"),
                    ("danger", "ui-tag-danger"),
                    ("contrast", "ui-tag-contrast"),
                ],
            ),
            ("rounded", &[("rounded", "ui-tag-rounded")]),
        ],
        control: false,
        about: "tag: a short label",
    },
    Component {
        name: "badge",
        elements: &["span"],
        input_types: &[],
        base: &["ui-badge"],
        groups: &[
            (
                "severity",
                &[
                    ("secondary", "ui-badge-secondary"),
                    ("success", "ui-badge-success"),
                    ("info", "ui-badge-info"),
                    ("warn", "ui-badge-warn"),
                    ("danger", "ui-badge-danger"),
                    ("contrast", "ui-badge-contrast"),
                ],
            ),
            (
                "size",
                &[
                    ("small", "ui-badge-sm"),
                    ("large", "ui-badge-lg"),
                    ("xlarge", "ui-badge-xl"),
                ],
            ),
        ],
        control: false,
        about: "badge: a count or a status",
    },
    Component {
        name: "avatar",
        elements: &["span", "img"],
        input_types: &[],
        base: &["ui-avatar"],
        groups: &[
            ("size", &[("large", "ui-avatar-lg"), ("xlarge", "ui-avatar-xl")]),
            ("circle", &[("circle", "ui-avatar-circle")]),
        ],
        control: false,
        about: "avatar: an image, or the first letter of its text",
    },
    // Tranche 2 (9 décembre 2026) : icônes et composants riches, en HTML
    // natif (`<details>`, `<dialog>`, `popover`), sans JavaScript.
    Component {
        name: "icon",
        elements: &["svg"],
        input_types: &[],
        base: &["ui-icon"],
        groups: &[
            ("style", &[("sharp", "")]),
            ("fill", &[("solid", "")]),
            ("weight", &[("light", ""), ("bold", "")]),
            (
                "size",
                &[
                    ("small", "ui-icon-sm"),
                    ("large", "ui-icon-lg"),
                    ("xlarge", "ui-icon-xl"),
                ],
            ),
            ("spin", &[("spin", "ui-icon-spin")]),
        ],
        control: false,
        about: "icon of ExhaustiveUI, `<svg ui=\"icon check\"></svg>`: the name comes first, then the options",
    },
    Component {
        name: "accordion",
        elements: &["details"],
        input_types: &[],
        base: &["ui-accordion"],
        groups: &[("variant", &[("outlined", "ui-accordion-outlined")])],
        control: false,
        about: "accordion panel: a `<details>` with its `<summary>`; the same `name` on several panels opens one at a time",
    },
    Component {
        name: "tabs",
        elements: &["div", "nav"],
        input_types: &[],
        base: &["ui-tabs"],
        groups: &[("fluid", &[("fluid", "ui-tabs-fluid")])],
        control: false,
        about: "tabs: a `<div>` of `<details name=\"...\">` (one panel per tab), or a `<nav>` of links with `aria-current=\"page\"` on the current one",
    },
    Component {
        name: "dialog",
        elements: &["dialog"],
        input_types: &[],
        base: &["ui-dialog"],
        groups: &[
            (
                "size",
                &[
                    ("small", "ui-dialog-sm"),
                    ("large", "ui-dialog-lg"),
                    ("xlarge", "ui-dialog-xl"),
                ],
            ),
            ("position", &[("top", "ui-dialog-top"), ("bottom", "ui-dialog-bottom")]),
        ],
        control: false,
        about: "modal dialog, opened by `<button commandfor=\"id\" command=\"show-modal\">`",
    },
    Component {
        name: "drawer",
        elements: &["dialog"],
        input_types: &[],
        base: &["ui-drawer"],
        groups: &[
            (
                "position",
                &[
                    ("left", "ui-drawer-left"),
                    ("right", "ui-drawer-right"),
                    ("top", "ui-drawer-top"),
                    ("bottom", "ui-drawer-bottom"),
                ],
            ),
            ("size", &[("large", "ui-drawer-lg"), ("full", "ui-drawer-full")]),
        ],
        control: false,
        about: "side panel (a modal `<dialog>` against an edge, left by default), opened like a dialog",
    },
    Component {
        name: "menu",
        elements: &["div", "nav"],
        input_types: &[],
        base: &["ui-menu"],
        groups: &[
            ("placement", &[("top", "ui-menu-top")]),
            ("align", &[("end", "ui-menu-end")]),
        ],
        control: false,
        about: "menu of links and buttons that pops up under the `<button popovertarget=\"id\">` that opens it",
    },
    Component {
        name: "popover",
        elements: &["div", "section", "aside"],
        input_types: &[],
        base: &["ui-popover"],
        groups: &[
            ("placement", &[("top", "ui-popover-top")]),
            ("align", &[("end", "ui-popover-end")]),
        ],
        control: false,
        about: "panel that pops up under the `<button popovertarget=\"id\">` that opens it",
    },
    Component {
        name: "tooltip",
        elements: &["span"],
        input_types: &[],
        base: &["ui-tooltip"],
        groups: &[(
            "position",
            &[
                ("top", "ui-tooltip-top"),
                ("bottom", "ui-tooltip-bottom"),
                ("left", "ui-tooltip-left"),
                ("right", "ui-tooltip-right"),
            ],
        )],
        control: false,
        about: "tooltip: a `<span>` inside the `<button>` or `<a>` it describes, shown on hover and keyboard focus; its text is part of the name of that button or link",
    },
    Component {
        name: "toast",
        elements: &["div", "p", "section", "dialog"],
        input_types: &[],
        base: &["ui-toast"],
        groups: &[
            (
                "severity",
                &[
                    ("success", "ui-toast-success"),
                    ("warn", "ui-toast-warn"),
                    ("error", "ui-toast-error"),
                    ("secondary", "ui-toast-secondary"),
                    ("contrast", "ui-toast-contrast"),
                ],
            ),
            (
                "position",
                &[
                    ("top-left", "ui-toast-top-left"),
                    ("top-center", "ui-toast-top-center"),
                    ("top-right", "ui-toast-top-right"),
                    ("bottom-left", "ui-toast-bottom-left"),
                    ("bottom-center", "ui-toast-bottom-center"),
                    ("bottom-right", "ui-toast-bottom-right"),
                ],
            ),
            ("sticky", &[("sticky", "ui-toast-sticky")]),
        ],
        control: false,
        about: "short-lived notification in a corner (bottom right by default) for the message after an action; fades out after 6 seconds unless `sticky`, stays while hovered",
    },
    // Tranche 3 (9 décembre 2026) : données et navigation, en HTML natif.
    Component {
        name: "datatable",
        elements: &["table"],
        input_types: &[],
        base: &["ui-datatable"],
        groups: &[
            ("striped", &[("striped", "ui-datatable-striped")]),
            ("gridlines", &[("gridlines", "ui-datatable-gridlines")]),
            ("hover", &[("hover", "ui-datatable-hover")]),
            ("size", &[("small", "ui-datatable-sm"), ("large", "ui-datatable-lg")]),
            ("sticky", &[("sticky", "ui-datatable-sticky")]),
            // Interface riche, tranche 2 (10 décembre 2026) : cellules
            // éditables, une par formulaire `ui="form"`, au clavier comme un
            // tableur ; module servi par Lingot.
            ("editable", &[("editable", "ui-datatable-editable")]),
            // Tranche 5 (10 décembre 2026) : sous 40rem, une carte par
            // ligne, chaque cellule précédée de son `data-label`.
            ("stack", &[("stack", "ui-datatable-stack")]),
        ],
        control: false,
        about: "data table: a `<table>` whose rows come from `{{#each <load>.rows}}`; `<th ui=\"sort <column>\">` makes a column sortable; `editable`: a spreadsheet of cell forms",
    },
    Component {
        name: "sort",
        elements: &["th"],
        input_types: &[],
        base: &["ui-datatable-sortable"],
        groups: &[],
        control: false,
        about: "sortable column header of a `ui=\"datatable\"`, `<th ui=\"sort name\">Name</th>`: the column must be in the `sort (...)` of the view; Lingot writes the link and `aria-sort`",
    },
    Component {
        name: "paginator",
        elements: &["nav"],
        input_types: &[],
        base: &["ui-paginator"],
        groups: &[],
        control: false,
        about: "pages of a paged load, `<nav ui=\"paginator notes\" aria-label=\"Pages\">` holding `<a rel=\"first\">` and `<a rel=\"next\">`: Lingot writes their address, or disables them",
    },
    Component {
        name: "empty",
        elements: &["div", "section", "p", "td", "li"],
        input_types: &[],
        base: &["ui-empty"],
        groups: &[],
        control: false,
        about: "empty state: what a list shows when it has no rows (`{{else}}` of `{{#each}}`), centered, with an icon and a link if wanted",
    },
    Component {
        name: "breadcrumb",
        elements: &["nav"],
        input_types: &[],
        base: &["ui-breadcrumb"],
        groups: &[],
        control: false,
        about: "breadcrumb, `<nav ui=\"breadcrumb\" aria-label=\"Breadcrumb\">` holding an `<ol>` of links, the current page marked `aria-current=\"page\"`",
    },
    Component {
        name: "steps",
        elements: &["ol"],
        input_types: &[],
        base: &["ui-steps"],
        groups: &[("vertical", &[("vertical", "ui-steps-vertical")])],
        control: false,
        about: "steps of a process, an `<ol>` of `<li>` (a link or a text each), the current one marked `aria-current=\"step\"`; the steps before it show as done",
    },
    Component {
        name: "progress",
        elements: &["progress"],
        input_types: &[],
        base: &["ui-progressbar"],
        groups: &[
            (
                "severity",
                &[
                    ("success", "ui-progressbar-success"),
                    ("warn", "ui-progressbar-warn"),
                    ("danger", "ui-progressbar-danger"),
                ],
            ),
            (
                "size",
                &[("small", "ui-progressbar-sm"), ("large", "ui-progressbar-lg")],
            ),
        ],
        control: true,
        about: "progress bar, a native `<progress value=\"..\" max=\"..\">` (without `value`: under way, animated); it needs a label",
    },
    Component {
        name: "meter",
        elements: &["meter"],
        input_types: &[],
        base: &["ui-meter"],
        groups: &[("size", &[("small", "ui-meter-sm"), ("large", "ui-meter-lg")])],
        control: true,
        about: "gauge, a native `<meter value min max low high optimum>`: green in the optimum range, amber, then red; it needs a label",
    },
    Component {
        name: "skeleton",
        elements: &["div", "span"],
        input_types: &[],
        base: &["ui-skeleton"],
        groups: &[(
            "shape",
            &[("circle", "ui-skeleton-circle"), ("text", "ui-skeleton-text")],
        )],
        control: false,
        about: "placeholder shape of content to come (hidden from screen readers), sized with utilities (`h-4 w-48`); `circle`, `text`",
    },
    // Carte (10 décembre 2026) : première bibliothèque embarquée (Leaflet).
    Component {
        name: "map",
        elements: &["div"],
        input_types: &[],
        base: &["ui-map"],
        groups: &[
            ("size", &[("small", "ui-map-sm"), ("large", "ui-map-lg")]),
            ("search", &[("search", "ui-map-search")]),
        ],
        control: false,
        about: "map (Leaflet, embedded) above its list of places: each `<a href data-lat data-lon>` inside is a marker, and without JavaScript the list alone shows; `search` reads the list again for the rectangle shown; `small`, `large`",
    },
    Component {
        name: "sidenav",
        elements: &["nav"],
        input_types: &[],
        base: &["ui-sidenav"],
        groups: &[],
        control: false,
        about: "side navigation, a named `<nav>` of links (current one `aria-current=\"page\"`), with `<p>` headings and `<hr>` separators",
    },
    // Tranche 5 (10 décembre 2026) : composants de mise en page et de
    // formulaire d'ExhaustiveUI en HTML natif, sans script.
    Component {
        name: "divider",
        elements: &["hr", "div"],
        input_types: &[],
        base: &["ui-divider"],
        groups: &[
            ("layout", &[("vertical", "ui-divider-vertical")]),
            (
                "type",
                &[("dashed", "ui-divider-dashed"), ("dotted", "ui-divider-dotted")],
            ),
            ("align", &[("start", "ui-divider-start"), ("end", "ui-divider-end")]),
        ],
        control: false,
        about: "separator: an `<hr>`, or a `<div>` whose short text sits between two lines (`align start|end`)",
    },
    Component {
        name: "fieldset",
        elements: &["fieldset"],
        input_types: &[],
        base: &["ui-fieldset"],
        groups: &[],
        control: false,
        about: "group of fields with a frame, a `<fieldset>` whose first child is its `<legend>`",
    },
    Component {
        name: "panel",
        elements: &["section", "div", "article", "aside"],
        input_types: &[],
        base: &["ui-panel"],
        groups: &[],
        control: false,
        about: "framed section whose first child is a `<header>` (a title, actions), then content and an optional `<footer>`",
    },
    Component {
        name: "chip",
        elements: &["span", "a", "li"],
        input_types: &[],
        base: &["ui-chip"],
        groups: &[],
        control: false,
        about: "rounded pill holding an image or avatar, an icon, a text, and a remove button if wanted (a `<form>` with a named `<button>`)",
    },
    Component {
        name: "inputgroup",
        elements: &["div", "span"],
        input_types: &[],
        base: &["ui-inputgroup"],
        groups: &[],
        control: false,
        about: "a `ui` field joined with addons (`<span>` text or icon) and buttons: `€`, `https://`, a search button",
    },
    Component {
        name: "iconfield",
        elements: &["span", "div"],
        input_types: &[],
        base: &["ui-iconfield"],
        groups: &[],
        control: false,
        about: "a decorative icon inside a `ui=\"input\"`, before it or after it (the order of the two children)",
    },
    Component {
        name: "floatlabel",
        elements: &["label"],
        input_types: &[],
        base: &["ui-floatlabel"],
        groups: &[("variant", &[("in", "ui-floatlabel-in"), ("on", "ui-floatlabel-on")])],
        control: false,
        about: "label inside an empty field that moves up when the field has the focus or a value: `<label ui=\"floatlabel\">` holding the field, then a `<span>` text",
    },
    Component {
        name: "iftalabel",
        elements: &["label"],
        input_types: &[],
        base: &["ui-iftalabel"],
        groups: &[],
        control: false,
        about: "small label always shown inside the top of the field: `<label ui=\"iftalabel\">` holding the field, then a `<span>` text",
    },
    Component {
        name: "slider",
        elements: &["input"],
        input_types: &["range"],
        base: &["ui-slider"],
        groups: &[("fluid", &[("fluid", "ui-slider-fluid")])],
        control: true,
        about: "slider, a native `<input type=\"range\" min max step>` in the primary color; arrows and Page Up/Down move it",
    },
    Component {
        name: "selectbutton",
        elements: &["fieldset"],
        input_types: &[],
        base: &["ui-selectbutton"],
        groups: &[("fluid", &[("fluid", "ui-selectbutton-fluid")])],
        control: false,
        about: "segmented buttons: a `<fieldset>`, its `<legend>`, then `<label>`s each holding a radio button (one choice) or a check box (several) and its text",
    },
    Component {
        name: "togglebutton",
        elements: &["label"],
        input_types: &[],
        base: &["ui-togglebutton"],
        groups: &[(
            "size",
            &[("small", "ui-togglebutton-sm"), ("large", "ui-togglebutton-lg")],
        )],
        control: false,
        about: "a check box shown as a button that stays pressed: `<label ui=\"togglebutton\"><input type=\"checkbox\" name=\"bold\"> Bold</label>`",
    },
    Component {
        name: "listbox",
        elements: &["select"],
        input_types: &[],
        base: &["ui-listbox"],
        groups: &[("fluid", &[("fluid", "ui-listbox-fluid")])],
        control: true,
        about: "list of options always open, a native `<select size=\"n\">` or `<select multiple>`",
    },
    Component {
        name: "timeline",
        elements: &["ol", "ul"],
        input_types: &[],
        base: &["ui-timeline"],
        groups: &[("layout", &[("horizontal", "ui-timeline-horizontal")])],
        control: false,
        about: "events in order, an `<ol>` of `<li>`, each starting with its `<time>` if wanted; markers and line drawn in CSS",
    },
    Component {
        name: "buttongroup",
        elements: &["div"],
        input_types: &[],
        base: &["ui-buttongroup"],
        groups: &[],
        control: false,
        about: "buttons joined in a named group (`role=\"group\"`); with a button that opens a `ui=\"menu\"`, a split button",
    },
    Component {
        name: "overlaybadge",
        elements: &["span"],
        input_types: &[],
        base: &["ui-overlaybadge"],
        groups: &[],
        control: false,
        about: "a `ui=\"badge\"` set on the corner of an icon or an avatar",
    },
    Component {
        name: "scrolltop",
        elements: &["a"],
        input_types: &[],
        base: &["ui-scrolltop"],
        groups: &[],
        control: false,
        about: "round link fixed in the corner back to the top of the page (`href=\"#top\"`, set by Lingot), shown once the page is scrolled",
    },
    Component {
        name: "scrollpanel",
        elements: &["div", "section"],
        input_types: &[],
        base: &["ui-scrollpanel"],
        groups: &[],
        control: false,
        about: "named region that scrolls, reachable with the keyboard; height by a class (`max-h-64`), 20rem at most otherwise",
    },
    Component {
        name: "toolbar",
        elements: &["div", "header"],
        input_types: &[],
        base: &["ui-toolbar"],
        groups: &[],
        control: false,
        about: "bar of commands in groups (`<div>` children, start and end); a layout, without the arrow-key model of an APG toolbar",
    },
    Component {
        name: "carousel",
        elements: &["ul", "ol"],
        input_types: &[],
        base: &["ui-carousel"],
        groups: &[("width", &[("wide", "ui-carousel-wide")])],
        control: false,
        about: "named list that scrolls sideways, each `<li>` snapping to the edge (`wide`: one at a time); arrows scroll it once focused",
    },
    Component {
        name: "tree",
        elements: &["ul"],
        input_types: &[],
        base: &["ui-tree"],
        groups: &[],
        control: false,
        about: "nested lists: a branch is a `<details>` whose `<summary>` names it, a leaf a link or a `<span>`; the current one `aria-current`",
    },
    // Tranche 6 (12 décembre 2026) : mot de passe, code à usage unique,
    // note en étoiles, agenda rendu par le serveur, bannière de profil.
    Component {
        name: "password",
        elements: &["input"],
        input_types: &["password"],
        base: &["ui-inputtext", "ui-password"],
        groups: &[
            ("size", &[("small", "ui-inputtext-sm"), ("large", "ui-inputtext-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
            ("fluid", &[("fluid", "ui-inputtext-fluid")]),
            ("meter", &[("meter", "ui-password-meter")]),
        ],
        control: true,
        about: "password field with a show/hide button; `meter` adds a strength bar under a new password (the native field without JavaScript)",
    },
    Component {
        name: "inputotp",
        elements: &["input"],
        input_types: &["", "text"],
        base: &["ui-inputtext", "ui-inputotp"],
        groups: &[
            ("size", &[("small", "ui-inputtext-sm"), ("large", "ui-inputtext-lg")]),
            ("filled", &[("filled", "ui-variant-filled")]),
            ("text", &[("text", "ui-inputotp-text")]),
        ],
        control: true,
        about: "one-time code: one field of `maxlength` digits (4 to 8) drawn as boxes; paste, SMS autofill and password managers work, one value is sent",
    },
    Component {
        name: "rating",
        elements: &["fieldset", "span", "div"],
        input_types: &[],
        base: &["ui-rating"],
        groups: &[("size", &[("small", "ui-rating-sm"), ("large", "ui-rating-lg")])],
        control: false,
        about: "star rating. To read: an empty `<span data-rating=\"3.5\">`, shown to the half star. To choose: a `<fieldset>` of radio buttons, without JavaScript",
    },
    Component {
        name: "scheduler",
        elements: &["div", "section"],
        input_types: &[],
        base: &["ui-scheduler"],
        groups: &[
            (
                "view",
                &[
                    ("week", "ui-scheduler-week"),
                    ("day", "ui-scheduler-day"),
                    ("month", "ui-scheduler-month"),
                ],
            ),
            ("sunday", &[("sunday", "ui-scheduler-sunday")]),
        ],
        control: false,
        about: "agenda drawn by the server from the events of a view: week (default), `day` or `month`, links to move, overlapping events side by side, a list on a phone, times in the time zone of the application; no JavaScript",
    },
    Component {
        name: "profile",
        elements: &["header", "section", "article", "div"],
        input_types: &[],
        base: &["ui-profile"],
        groups: &[("align", &[("center", "ui-profile-center")])],
        control: false,
        about: "profile banner: a cover `<img>` if wanted, a `ui=\"avatar\"`, a `<div>` with the name (a heading) and a line of text, a `<div>` of actions, a `<dl>` of counters",
    },
    Component {
        name: "chart",
        elements: &["figure", "div", "span"],
        input_types: &[],
        base: &["ui-chart"],
        groups: &[
            (
                "type",
                &[
                    ("bar", "ui-chart-bar"),
                    ("line", "ui-chart-line"),
                    ("area", "ui-chart-area"),
                    ("pie", "ui-chart-pie"),
                    ("donut", "ui-chart-donut"),
                    ("sparkline", "ui-chart-sparkline"),
                ],
            ),
            ("horizontal", &[("horizontal", "ui-chart-horizontal")]),
            ("stacked", &[("stacked", "ui-chart-stacked")]),
            ("zero", &[("zero", "ui-chart-from-zero")]),
            ("size", &[("small", "ui-chart-sm"), ("large", "ui-chart-lg")]),
        ],
        control: false,
        about: "chart drawn by the server, in SVG, from the rows of a view: `bar` (default; `horizontal`, `stacked`), `line`, `area` (`stacked`), `pie`, `donut`, and `sparkline` on a `<span>`; legend, round axes, a table of the data; no JavaScript",
    },
];

/// Textes d'un graphique (`data-chart-labels`) : le nom de l'axe, celui de
/// la valeur, le titre de la table des données, ce que dit un graphique
/// sans donnée ; puis, facultatifs, le nom du reste (les plus petites
/// séries ou parts au-delà de huit) et celui d'une valeur `null` de
/// `data-x` ou de `data-series` (un tiret sans lui).
pub const CHART_LABELS: &[&str] = &["Month", "Sales", "Data", "No data"];
/// Textes facultatifs d'un graphique, après les quatre premiers.
pub const CHART_LABELS_MORE: usize = 2;

/// Points dessinés par un graphique, au plus, sans `data-chart-max`.
pub const CHART_MAX_POINTS: usize = 500;
/// La plus grande borne qu'un `data-chart-max` déclare (rapport n° 69,
/// A-m1). Une vue peut rendre plus de lignes depuis `[server]
/// max_view_rows` (28 décembre 2026) : elle se groupe ou se réduit alors.
pub const CHART_MAX_DECLARED: usize = 1_000;

/// Couleurs de série d'un graphique : au-delà, le reste est regroupé.
pub const CHART_SERIES: usize = 8;

/// Classes que le serveur écrit dans un graphique dont la balise porte
/// `classes` : la feuille les garde avec lui, et seulement celles de son
/// type.
pub fn chart_classes(classes: &[&str]) -> Vec<&'static str> {
    let has = |c: &str| classes.contains(&c);
    let mut out = vec![
        "ui-chart-s0",
        "ui-chart-s1",
        "ui-chart-s2",
        "ui-chart-s3",
        "ui-chart-s4",
        "ui-chart-s5",
        "ui-chart-s6",
        "ui-chart-s7",
        "ui-chart-s8",
    ];
    if has("ui-chart-sparkline") {
        out.extend(["ui-chart-path", "ui-chart-dot"]);
        return out;
    }
    out.extend(["ui-chart-legend", "ui-chart-data", "ui-chart-empty"]);
    if has("ui-chart-pie") || has("ui-chart-donut") {
        out.extend(["ui-chart-round", "ui-chart-slices", "ui-chart-total"]);
    } else if has("ui-chart-horizontal") {
        out.extend([
            "ui-chart-plot",
            "ui-chart-grid",
            "ui-chart-label",
            "ui-chart-value",
            "ui-chart-base",
            "ui-chart-x",
            "ui-chart-x-start",
            "ui-chart-x-end",
        ]);
    } else {
        out.extend([
            "ui-chart-body",
            "ui-chart-axis",
            "ui-chart-plot",
            "ui-chart-grid",
            "ui-chart-dense",
            "ui-chart-base",
            "ui-chart-x",
            "ui-chart-x-start",
            "ui-chart-x-end",
            "ui-chart-h1",
            "ui-chart-h2",
            "ui-chart-h3",
            "ui-chart-h4",
        ]);
        if has("ui-chart-line") || has("ui-chart-area") {
            out.extend(["ui-chart-path", "ui-chart-dot", "ui-chart-hit"]);
        }
        if has("ui-chart-area") {
            out.push("ui-chart-fill");
        }
    }
    out
}

/// Composants dont le premier mot après le nom est un argument : la colonne
/// d'un en-tête triable, le chargement d'une pagination.
pub const ARGUMENT: &[(&str, &str, &str)] = &[
    (
        "sort",
        "a column name",
        "write the column after `sort`, as named in the `sort (...)` of the view: `<th ui=\"sort name\">Name</th>`",
    ),
    (
        "paginator",
        "a load name",
        "write the name of the paged load after `paginator`: `<nav ui=\"paginator notes\" aria-label=\"Pages\">`",
    ),
    // Interface riche, tranche 3 (10 décembre 2026).
    (
        "reference",
        "a view name",
        "write the search view after `reference`: `<select ui=\"reference find_notes\" name=\"note_id\">`; the view takes one `text` parameter read by `matches`, and selects `id` then a `text` label",
    ),
];

/// Textes d'un choix multiple (`data-multiselect-labels`), dans l'ordre :
/// le bouton qui retire une étiquette (suivi de son texte), puis le nombre
/// de résultats du filtre, aucun, un, plusieurs (`#` : le nombre). Les
/// textes de l'exemple ; l'application écrit les siens.
pub const MULTISELECT_LABELS: &[&str] = &["Remove", "No match", "1 match", "# matches"];
/// Textes d'une référence (`data-reference-labels`) : aucun résultat, un,
/// plusieurs (`#`), et la recherche qui a échoué.
pub const REFERENCE_LABELS: &[&str] = &["No match", "1 match", "# matches", "Search failed"];

/// Textes d'une carte (`data-map-labels`) : zoom avant, zoom arrière,
/// fermer la bulle, et le nombre de lieux montrés (`#`).
pub const MAP_LABELS: &[&str] = &["Zoom in", "Zoom out", "Close", "# places"];

/// Textes d'un mot de passe (`data-password-labels`) : le nom du bouton qui
/// le montre, puis, avec `meter`, les trois niveaux de force.
pub const PASSWORD_LABELS: &[&str] = &["Show password", "Weak", "Medium", "Strong"];

/// Textes d'un agenda (`data-scheduler-labels`) : période d'avant, d'après,
/// aujourd'hui, les trois vues, et ce que dit une période sans événement.
pub const SCHEDULER_LABELS: &[&str] = &["Previous", "Next", "Today", "Day", "Week", "Month", "No event"];

/// Classes que Lingot écrit au rendu dans un agenda : la feuille les garde
/// (les trois vues comprises, le visiteur passant de l'une à l'autre).
pub const SCHEDULER_CLASSES: &[&str] = &[
    "ui-scheduler-week",
    "ui-scheduler-day",
    "ui-scheduler-month",
    "ui-scheduler-header",
    "ui-scheduler-nav",
    "ui-scheduler-title",
    "ui-scheduler-views",
    "ui-scheduler-grid",
    "ui-scheduler-hours",
    "ui-scheduler-col",
    "ui-scheduler-today",
    "ui-scheduler-out",
    "ui-scheduler-date",
    "ui-scheduler-allday",
    "ui-scheduler-events",
    "ui-scheduler-event",
    "ui-scheduler-c1",
    "ui-scheduler-c2",
    "ui-scheduler-c3",
    "ui-scheduler-c4",
    "ui-scheduler-c5",
    "ui-scheduler-c6",
    "ui-scheduler-wide",
    "ui-scheduler-short",
    "ui-scheduler-list",
    "ui-scheduler-more",
    "ui-scheduler-over",
    "ui-scheduler-empty",
];

/// Noms qu'un agent peut écrire d'après ExhaustiveUI ou PrimeNG, et le nom
/// de Lingot.
pub const ALIASES: &[(&str, &str)] = &[
    ("inputtext", "input"),
    ("radiobutton", "radio"),
    ("toggleswitch", "switch"),
    ("toggle", "switch"),
    // Rapport n° 50, B12 : « dropdown » nomme un menu d'actions chez
    // Bootstrap, Radix, shadcn, DaisyUI et Flowbite ; PrimeNG a renommé son
    // `Dropdown` en `Select` (v18). L'outil `ui_component` cite aussi
    // `select`, et `<select ui="dropdown">` propose `select` (`expand`).
    ("dropdown", "menu"),
    ("spinner", "icon spinner spin"),
    ("loader", "icon spinner spin"),
    ("offcanvas", "drawer"),
    ("sheet", "drawer"),
    ("popup", "dialog"),
    ("confirm", "dialog"),
    ("navbar", "sidenav"),
    ("pill", "tag rounded"),
    ("alert", "message"),
    ("datepicker", "input calendar"),
    ("date", "input calendar"),
    ("calendar", "input calendar"),
    ("fileupload", "file"),
    ("upload", "file"),
    ("autocomplete", "select filter"),
    // Interface riche, tranche 2 (10 décembre 2026).
    ("markdown", "textarea markdown"),
    ("editor", "textarea markdown"),
    ("richtext", "textarea markdown"),
    ("wysiwyg", "textarea markdown"),
    ("datagrid", "datatable editable"),
    ("grid", "datatable editable"),
    ("spreadsheet", "datatable editable"),
    ("combobox", "select filter"),
    // Interface riche, tranche 3 (10 décembre 2026) : les sélecteurs.
    ("multiple", "multiselect"),
    ("tags", "multiselect"),
    ("chips", "multiselect"),
    ("taginput", "multiselect"),
    ("tagsinput", "multiselect"),
    ("lookup", "reference"),
    ("typeahead", "reference"),
    ("relation", "reference"),
    ("foreignkey", "reference"),
    ("tabview", "tabs"),
    ("tab", "tabs"),
    ("modal", "dialog"),
    ("confirmdialog", "dialog"),
    ("sidebar", "drawer"),
    ("overlaypanel", "popover"),
    ("tieredmenu", "menu"),
    ("dropdownmenu", "menu"),
    ("svgicon", "icon"),
    ("pi", "icon"),
    ("notification", "toast"),
    ("snackbar", "toast"),
    ("table", "datatable"),
    ("treetable", "datatable"),
    ("pagination", "paginator"),
    ("pager", "paginator"),
    ("stepper", "steps"),
    ("progressbar", "progress"),
    ("knob", "meter"),
    ("gauge", "meter"),
    ("placeholder", "skeleton"),
    ("emptystate", "empty"),
    ("panelmenu", "sidenav"),
    ("sidemenu", "sidenav"),
    // Tranche 5 (10 décembre 2026).
    ("separator", "divider"),
    ("hr", "divider"),
    ("checkboxgroup", "fieldset"),
    ("radiobuttongroup", "fieldset"),
    ("radiogroup", "fieldset"),
    ("splitbutton", "buttongroup"),
    ("btngroup", "buttongroup"),
    ("inlinemessage", "message simple small"),
    ("inputnumber", "input"),
    ("number", "input"),
    ("timepicker", "input"),
    ("time", "input"),
    ("tabmenu", "tabs"),
    ("confirmpopup", "popover"),
    ("progressspinner", "icon spinner spin"),
    ("range", "slider"),
    ("segmented", "selectbutton"),
    ("segmentedcontrol", "selectbutton"),
    ("togglegroup", "selectbutton"),
    ("floatinglabel", "floatlabel"),
    ("inputicon", "iconfield"),
    ("backtotop", "scrolltop"),
    ("scrolltotop", "scrolltop"),
    ("scrollarea", "scrollpanel"),
    ("slideshow", "carousel"),
    ("slides", "carousel"),
    ("treeview", "tree"),
    ("events", "timeline"),
    // Tranche 6 (12 décembre 2026).
    ("inputpassword", "password"),
    ("passwordinput", "password"),
    ("otp", "inputotp"),
    ("pincode", "inputotp"),
    ("pin", "inputotp"),
    ("verificationcode", "inputotp"),
    ("stars", "rating"),
    ("rate", "rating"),
    ("starrating", "rating"),
    ("agenda", "scheduler"),
    ("fullcalendar", "scheduler"),
    ("eventcalendar", "scheduler"),
    ("schedule", "scheduler"),
    ("planner", "scheduler"),
    ("profilebanner", "profile"),
    ("profileheader", "profile"),
    ("userheader", "profile"),
    ("cover", "profile"),
    ("hero", "profile"),
    // Graphiques (14 décembre 2026).
    ("graph", "chart"),
    ("charts", "chart"),
    ("plot", "chart"),
    ("barchart", "chart"),
    ("linechart", "chart"),
    ("piechart", "chart"),
    ("doughnut", "chart"),
    ("sparkline", "chart"),
    ("histogram", "chart"),
];

/// Ce qu'un attribut `ui` produit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expanded {
    pub component: &'static str,
    /// Classes, dans l'ordre : celles du composant, puis des options.
    pub classes: Vec<&'static str>,
    /// Le composant est un champ de formulaire.
    pub control: bool,
    /// Attribut ajouté (nom, valeur) si l'auteur ne l'a pas écrit.
    pub attrs: Vec<(&'static str, &'static str)>,
    /// Une icône : les attributs de son `<svg>` (posés par Lingot, que
    /// l'auteur n'écrit pas) et son contenu, `<path d="..."/>`.
    pub svg: Option<(Vec<(&'static str, String)>, String)>,
    /// L'argument d'un composant qui en prend un (tranche 3) : la colonne de
    /// `sort`, le chargement de `paginator`.
    pub arg: Option<String>,
}

/// Attributs d'un `<svg ui="icon">` que Lingot pose.
pub const ICON_ATTRS: &[&str] = &[
    "viewbox",
    "width",
    "height",
    "fill",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "focusable",
    "role",
    "aria-hidden",
    "xmlns",
];

/// Distance d'édition de Levenshtein, bornée aux mots courts.
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

/// Le candidat le plus proche, s'il l'est assez (un tiers des lettres).
pub fn closest<'a>(word: &str, candidates: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    // Rapport n° 46, M1 : pas de distance pour un mot démesuré, ni pour un
    // candidat de longueur trop différente.
    let len = word.chars().count();
    if len > 64 {
        return None;
    }
    let limit = (len / 3).max(1);
    let candidates: Vec<&'a str> = candidates.into_iter().collect();
    // Rapport n° 50, B7, B9 : la casse seule ne fait pas un autre mot
    // (`BUTTON` → `button`, `P-4` → `p-4`, pas `m-4`).
    if let Some(c) = candidates.iter().find(|c| c.eq_ignore_ascii_case(word)) {
        return Some(c);
    }
    let lower = word.to_lowercase();
    candidates
        .into_iter()
        .filter(|c| c.chars().count().abs_diff(len) <= limit)
        .map(|c| (distance(&lower, c), c))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

fn names() -> String {
    let n: Vec<String> = COMPONENTS.iter().map(|c| format!("`{}`", c.name)).collect();
    n.join(", ")
}

pub fn component(name: &str) -> Option<&'static Component> {
    COMPONENTS.iter().find(|c| c.name == name)
}

/// Lit la valeur d'un attribut `ui` posé sur `element` (en minuscules) ;
/// `input_type` : le `type` d'un `<input>`, décodé, en minuscules (`None`
/// sans attribut `type`). `Err((message, fix))` en anglais.
pub fn expand(value: &str, element: &str, input_type: Option<&str>) -> Result<Expanded, (String, String)> {
    let mut words = value.split_ascii_whitespace();
    let Some(name) = words.next() else {
        return Err((
            "empty `ui` attribute".into(),
            format!("name a component: `ui=\"button\"`; components are {}", names()),
        ));
    };
    let Some(comp) = component(name) else {
        let lower = name.to_ascii_lowercase();
        let alias = ALIASES.iter().find(|a| a.0 == lower).map(|a| match a.1 {
            // `<select ui="dropdown">` : le champ, non le menu.
            "menu" if element == "select" && lower == "dropdown" => "select",
            t => t,
        });
        // Tranche 5 : le champ d'heure est un `input` de `type="time"`.
        if matches!(lower.as_str(), "time" | "timepicker") {
            return Err((
                format!("unknown component `{}` in `ui`", crate::shown(name)),
                "a time is chosen in the native field: `<input ui=\"input\" type=\"time\" name=\"start\" step=\"900\">` (`step` in seconds, `min` and `max` as `HH:MM`)".into(),
            ));
        }
        let near = alias.or_else(|| closest(name, COMPONENTS.iter().map(|c| c.name)));
        return Err((
            format!("unknown component `{}` in `ui`", crate::shown(name)),
            match near {
                Some(n) => format!("did you mean `{n}`? components are {}", names()),
                None => format!("components are {}", names()),
            },
        ));
    };
    if !comp.elements.contains(&element) {
        let on: Vec<String> = comp.elements.iter().map(|e| format!("`<{e}>`")).collect();
        let fits: Vec<&str> = COMPONENTS
            .iter()
            .filter(|c| c.elements.contains(&element) && fits_type(c, element, input_type))
            .map(|c| c.name)
            .collect();
        return Err((
            format!("component `{name}` does not go on `<{element}>`"),
            if fits.is_empty() {
                format!("put `ui=\"{name}\"` on {}", on.join(" or "))
            } else {
                let f: Vec<String> = fits.iter().map(|f| format!("`{f}`")).collect();
                format!(
                    "put `ui=\"{name}\"` on {}; on `<{element}>`, use {}",
                    on.join(" or "),
                    f.join(" or ")
                )
            },
        ));
    }
    if !fits_type(comp, element, input_type) {
        let t = input_type.unwrap_or("");
        let fits: Vec<String> = COMPONENTS
            .iter()
            .filter(|c| c.elements.contains(&"input") && fits_type(c, "input", input_type))
            .map(|c| format!("`ui=\"{}\"`", c.name))
            .collect();
        let types: Vec<String> = comp
            .input_types
            .iter()
            .filter(|t| !t.is_empty())
            .map(|t| format!("`{t}`"))
            .collect();
        return Err((
            format!("component `{name}` does not go on `<input type=\"{t}\">`"),
            if fits.is_empty() {
                format!("`{name}` takes `type` {}", types.join(", "))
            } else {
                format!(
                    "use {} on this field; `{name}` takes `type` {}",
                    fits.join(" or "),
                    types.join(", ")
                )
            },
        ));
    }
    let mut classes: Vec<&'static str> = comp.base.to_vec();
    let mut taken: Vec<(&str, &str)> = Vec::new();
    let mut arg = None;
    if let Some((_, what, fix)) = ARGUMENT.iter().find(|a| a.0 == comp.name) {
        let Some(a) = words.next() else {
            return Err((format!("`ui=\"{}\"` needs {what}", comp.name), fix.to_string()));
        };
        let ok = a.starts_with(|c: char| c.is_ascii_lowercase())
            && a.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && a.len() <= 64;
        if !ok {
            return Err((format!("`{}` is not {what}", crate::shown(a)), fix.to_string()));
        }
        arg = Some(a.to_string());
    }
    // Une icône : son nom d'abord.
    let mut icon: Option<&'static crate::icons::Icon> = None;
    if comp.name == "icon" {
        let Some(n) = words.next() else {
            return Err((
                "an icon needs a name".into(),
                "write its name after `icon`: `<svg ui=\"icon check\"></svg>`, then the options (`sharp`, `solid`, `light`, `bold`, `small`, `large`, `xlarge`, `spin`)".into(),
            ));
        };
        let option = comp.groups.iter().any(|g| g.1.iter().any(|o| o.0 == n));
        match crate::icons::get(n) {
            Some(i) => icon = Some(i),
            None if option => {
                return Err((
                    format!("an icon needs a name before its option `{n}`"),
                    format!("write the name first: `ui=\"icon check {n}\"`"),
                ));
            }
            None => {
                return Err((format!("unknown icon `{}`", crate::shown(n)), crate::icons::suggest(n)));
            }
        }
    }
    for word in words {
        let found = comp
            .groups
            .iter()
            .find_map(|(g, opts)| opts.iter().find(|o| o.0 == word).map(|o| (*g, o.1)));
        let Some((group, class)) = found else {
            let all: Vec<&str> = comp.groups.iter().flat_map(|g| g.1.iter().map(|o| o.0)).collect();
            let list: Vec<String> = all.iter().map(|o| format!("`{o}`")).collect();
            let near = closest(word, all.iter().copied());
            let msg = format!("unknown option `{}` for component `{name}`", crate::shown(word));
            // Interface riche, tranche 3 : les sélecteurs sont leurs propres
            // composants, qu'un agent cherche d'abord comme options.
            if comp.name == "select" {
                let lower = word.to_ascii_lowercase();
                if matches!(lower.as_str(), "tags" | "multiple" | "multi" | "chips" | "multiselect") {
                    return Err((
                        msg,
                        "a choice of several values is its own component: `<select multiple ui=\"multiselect\" name=\"tags\">`, its parameter a `json` list".into(),
                    ));
                }
                if matches!(lower.as_str(), "reference" | "search" | "remote" | "lookup" | "async") {
                    return Err((
                        msg,
                        "a row found by a search is its own component: `<select ui=\"reference find_notes\" name=\"note_id\">`, `find_notes` a search view".into(),
                    ));
                }
            }
            return Err((
                msg,
                match (near, all.is_empty()) {
                    (_, true) => format!("`{name}` takes no option: write `ui=\"{name}\"`"),
                    (Some(n), _) => format!("did you mean `{n}`? options of `{name}`: {}", list.join(", ")),
                    (None, _) => format!("options of `{name}`: {}", list.join(", ")),
                },
            ));
        };
        if let Some((_, first)) = taken.iter().find(|t| t.0 == group) {
            // Rapport n° 54, m10 : une option écrite deux fois n'a qu'une
            // correction, la valeur sans la répétition.
            if *first == word {
                let mut once: Vec<&str> = Vec::new();
                for w in value.split_ascii_whitespace() {
                    if !once.contains(&w) {
                        once.push(w);
                    }
                }
                return Err((
                    format!("option `{word}` is written twice"),
                    format!("write `{word}` once: `ui=\"{}\"`", once.join(" ")),
                ));
            }
            return Err((
                format!("options `{first}` and `{word}` of component `{name}` exclude each other"),
                format!("keep one {group}: remove `{word}` or `{first}`"),
            ));
        }
        taken.push((group, word));
        if !class.is_empty() {
            classes.push(class);
        }
    }
    let has = |g: &str| taken.iter().any(|t| t.0 == g);
    let mut attrs = Vec::new();
    match comp.name {
        "switch" => attrs.push(("role", "switch")),
        "avatar" if element != "img" => classes.push("ui-avatar-letter"),
        "avatar" => classes.push("ui-avatar-image"),
        "message" => {
            let sev = taken.iter().find(|t| t.0 == "severity").map(|t| t.1);
            if sev.is_none() {
                classes.insert(1, "ui-message-info");
            }
            // Une erreur ou un avertissement s'annonce ; le reste se lit.
            attrs.push((
                "role",
                if matches!(sev, Some("error" | "warn")) {
                    "alert"
                } else {
                    "status"
                },
            ));
        }
        // Repli des navigateurs sans commandes d'invocation : le dialogue
        // est aussi un `popover`, que `popovertarget` ouvre (non modal).
        "dialog" | "menu" | "popover" => attrs.push(("popover", "auto")),
        "drawer" => {
            if !has("position") {
                classes.insert(1, "ui-drawer-left");
            }
            attrs.push(("popover", "auto"));
        }
        "tooltip" if !has("position") => classes.insert(1, "ui-tooltip-top"),
        "sort" => attrs.push(("scope", "col")),
        // Tranche 5 (10 décembre 2026).
        "divider" if element == "hr" && has("align") => {
            return Err((
                "option `start` or `end` on an `<hr ui=\"divider\">`".into(),
                "an `<hr>` has no text to place: write `<div ui=\"divider start\">Or</div>` for a text between two lines, or remove the option".into(),
            ));
        }
        "divider" if element == "div" && has("layout") => {
            return Err((
                "option `vertical` on a `<div ui=\"divider\">`".into(),
                "a vertical separator has no text: write `<hr ui=\"divider vertical\">` between the items of a row (`flex`)".into(),
            ));
        }
        "divider" if has("layout") => attrs.push(("aria-orientation", "vertical")),
        "datatable" if has("stack") && has("editable") => {
            return Err((
                "options `stack` and `editable` exclude each other".into(),
                "a grid edited like a spreadsheet keeps its rows and columns: remove `stack`, the table then scrolls sideways on a phone; or remove `editable` and edit each row on its own page".into(),
            ));
        }
        "buttongroup" => attrs.push(("role", "group")),
        "scrolltop" => attrs.push(("href", "#top")),
        "scrollpanel" => {
            attrs.push(("tabindex", "0"));
            attrs.push(("role", "region"));
        }
        "carousel" => attrs.push(("tabindex", "0")),
        // Rapport n° 60, m21 : une chronologie horizontale défile ; elle
        // prend le focus pour que les flèches la parcourent (Safari ne
        // rend pas focalisable une zone qui défile).
        "timeline" if has("layout") => attrs.push(("tabindex", "0")),
        "skeleton" => attrs.push(("aria-hidden", "true")),
        // Tranche 6 (12 décembre 2026). Un code à usage unique : le clavier
        // des chiffres, le remplissage par SMS, rien de corrigé ni de mis
        // en majuscules.
        "inputotp" => {
            attrs.push(("autocomplete", "one-time-code"));
            if has("text") {
                attrs.push(("autocapitalize", "characters"));
            } else {
                attrs.push(("inputmode", "numeric"));
                attrs.push(("pattern", "[0-9]*"));
            }
            attrs.push(("spellcheck", "false"));
            attrs.push(("autocorrect", "off"));
        }
        // Une note à lire est une image nommée ; à choisir, un groupe de
        // boutons radio.
        "rating" if element != "fieldset" => {
            classes.push("ui-rating-read");
            attrs.push(("role", "img"));
        }
        // Graphiques (14 décembre 2026) : des barres par défaut ; chaque
        // option ne va qu'avec les types qu'elle sait dessiner.
        "chart" => {
            let kind = taken.iter().find(|t| t.0 == "type").map_or("bar", |t| t.1);
            if !has("type") {
                classes.insert(1, "ui-chart-bar");
            }
            let not = |option: &str, with: &str, fix: &str| {
                Err((
                    format!("option `{option}` on a `{kind}` chart"),
                    format!("`{option}` goes with {with}: remove it, or {fix}"),
                ))
            };
            if has("horizontal") && kind != "bar" {
                return not("horizontal", "`bar`", "write `ui=\"chart bar horizontal\"`");
            }
            if has("stacked") && !matches!(kind, "bar" | "area") {
                return not(
                    "stacked",
                    "`bar` and `area`",
                    "write `ui=\"chart area stacked\"` for parts of a whole over time",
                );
            }
            if has("zero") && !matches!(kind, "line" | "sparkline") {
                return not(
                    "zero",
                    "`line` and `sparkline` (bars, areas and parts always start from zero)",
                    "write `ui=\"chart line zero\"`",
                );
            }
            if (kind == "sparkline") != (element == "span") {
                return Err(if kind == "sparkline" {
                    (
                        format!("a `sparkline` chart on `<{element}>`"),
                        "a sparkline is drawn in a line of text: write `<span ui=\"chart sparkline\" aria-label=\"Sales, last 12 months\">...</span>`".into(),
                    )
                } else {
                    (
                        format!("a `{kind}` chart on `<span>`"),
                        format!(
                            "write it on a block, `<figure ui=\"chart {kind}\" ...>`; only `ui=\"chart sparkline\"` goes on a `<span>`"
                        ),
                    )
                });
            }
            // Un `<div>` nommé par `aria-label` est un groupe ; un
            // sparkline, une image.
            match element {
                "div" => attrs.push(("role", "group")),
                "span" => attrs.push(("role", "img")),
                _ => {}
            }
        }
        "scheduler" => {
            if !has("view") {
                classes.insert(1, "ui-scheduler-week");
            }
            // Un `<div>` nommé par `aria-label` est un groupe.
            if element == "div" {
                attrs.push(("role", "group"));
            }
        }
        "toast" => {
            let sev = taken.iter().find(|t| t.0 == "severity").map(|t| t.1);
            if sev.is_none() {
                classes.insert(1, "ui-toast-info");
            }
            // Rapport n° 47, M9 : en bas à droite, la notification ne couvre
            // pas l'en-tête (navigation, menu du compte).
            if !has("position") {
                classes.push("ui-toast-bottom-right");
            }
            // Un `<dialog>` se montre avec la page ; son bouton
            // `command="close"` le ferme.
            if element == "dialog" {
                attrs.push(("open", ""));
            }
            attrs.push((
                "role",
                if matches!(sev, Some("error" | "warn")) {
                    "alert"
                } else {
                    "status"
                },
            ));
        }
        _ => {}
    }
    let w = |o: &str| taken.iter().any(|t| t.1 == o);
    let svg = match icon {
        Some(i) => {
            if w("solid") && (w("light") || w("bold")) {
                return Err((
                    "options `solid` and a weight exclude each other".to_string(),
                    "a solid icon has no stroke weight: remove `light` or `bold`, or `solid`".to_string(),
                ));
            }
            let look = crate::icons::Look {
                sharp: w("sharp"),
                solid: w("solid"),
                weight: if w("light") {
                    0
                } else if w("bold") {
                    2
                } else {
                    1
                },
            };
            Some(crate::icons::render(i, look))
        }
        None => None,
    };
    Ok(Expanded {
        component: comp.name,
        classes,
        control: comp.control,
        attrs,
        svg,
        arg,
    })
}

/// La valeur de `ui` qui pose une classe `ui-*` écrite à la main (rapport
/// n° 47, B8) : `ui-button-outlined` → `button outlined`, une classe du
/// module de la liste filtrée → `select filter`, un nom d'ExhaustiveUI
/// (`ui-inputtext`) → son composant. `None` : aucun composant connu.
pub fn ui_for_class(class: &str) -> Option<String> {
    for c in COMPONENTS {
        if c.base.contains(&class) {
            return Some(c.name.to_string());
        }
        for (_, opts) in c.groups {
            if let Some((o, _)) = opts.iter().find(|o| !o.1.is_empty() && o.1 == class) {
                return Some(format!("{} {o}", c.name));
            }
        }
    }
    let rest = class.strip_prefix(crate::CLASS_PREFIX)?;
    if rest.starts_with("combobox") {
        return Some("select filter".into());
    }
    // Les éléments du module des sélecteurs (tranche 3).
    if rest.starts_with("picker") {
        return Some("multiselect".into());
    }
    let first = rest.split('-').next().unwrap_or(rest);
    if component(first).is_some() {
        return Some(first.to_string());
    }
    ALIASES.iter().find(|a| a.0 == first).map(|a| a.1.to_string())
}

fn fits_type(c: &Component, element: &str, input_type: Option<&str>) -> bool {
    element != "input" || c.input_types.contains(&input_type.unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_become_classes() {
        let e = expand("button outlined small danger", "button", None).unwrap();
        assert_eq!(
            e.classes,
            vec!["ui-button", "ui-button-outlined", "ui-button-sm", "ui-button-danger"]
        );
        assert!(!e.control);
        let e = expand("input", "input", Some("email")).unwrap();
        assert_eq!(e.classes, vec!["ui-inputtext"]);
        assert!(e.control);
        assert_eq!(
            expand("input fluid", "input", None).unwrap().classes[1],
            "ui-inputtext-fluid"
        );
        assert_eq!(expand("input", "input", Some("date")).unwrap().component, "input");
        let s = expand("switch", "input", Some("checkbox")).unwrap();
        assert_eq!(s.attrs, vec![("role", "switch")]);
        let m = expand("message", "div", None).unwrap();
        assert_eq!(m.classes, vec!["ui-message", "ui-message-info"]);
        assert_eq!(m.attrs, vec![("role", "status")]);
        let m = expand("message error small", "p", None).unwrap();
        assert_eq!(m.classes, vec!["ui-message", "ui-message-error", "ui-message-sm"]);
        assert_eq!(m.attrs, vec![("role", "alert")]);
        assert_eq!(
            expand("avatar circle", "span", None).unwrap().classes,
            vec!["ui-avatar", "ui-avatar-circle", "ui-avatar-letter"]
        );
    }

    #[test]
    fn an_unknown_option_proposes_the_closest() {
        let (msg, fix) = expand("button outline", "button", None).unwrap_err();
        assert_eq!(msg, "unknown option `outline` for component `button`");
        assert!(fix.starts_with("did you mean `outlined`?"), "{fix}");
        let (_, fix) = expand("label big", "label", None).unwrap_err();
        assert!(fix.contains("takes no option"), "{fix}");
    }

    #[test]
    fn an_unknown_component_proposes_the_closest_or_the_alias() {
        let (msg, fix) = expand("buton", "button", None).unwrap_err();
        assert_eq!(msg, "unknown component `buton` in `ui`");
        assert!(fix.starts_with("did you mean `button`?"), "{fix}");
        let (_, fix) = expand("toggleswitch", "input", Some("checkbox")).unwrap_err();
        assert!(fix.starts_with("did you mean `switch`?"), "{fix}");
        let (_, fix) = expand("", "div", None).unwrap_err();
        assert!(fix.contains("`button`"), "{fix}");
    }

    #[test]
    fn exclusive_options_are_refused() {
        let (msg, _) = expand("button small large", "button", None).unwrap_err();
        assert_eq!(
            msg,
            "options `small` and `large` of component `button` exclude each other"
        );
        let (msg, _) = expand("tag info info", "span", None).unwrap_err();
        assert_eq!(msg, "option `info` is written twice");
    }

    #[test]
    fn an_option_written_twice_is_written_once() {
        let (msg, fix) = expand("form autosave autosave", "form", None).unwrap_err();
        assert_eq!(msg, "option `autosave` is written twice");
        assert_eq!(fix, "write `autosave` once: `ui=\"form autosave\"`");
        let (_, fix) = expand("tag  info rounded info", "span", None).unwrap_err();
        assert_eq!(fix, "write `info` once: `ui=\"tag info rounded\"`");
        // Deux options d'un même groupe gardent leur correction.
        let (_, fix) = expand("button small large", "button", None).unwrap_err();
        assert!(fix.starts_with("keep one "), "{fix}");
    }

    #[test]
    fn the_element_must_fit() {
        let (msg, fix) = expand("button", "div", None).unwrap_err();
        assert_eq!(msg, "component `button` does not go on `<div>`");
        assert!(fix.contains("`<button>` or `<a>`"), "{fix}");
        let (msg, fix) = expand("input", "input", Some("checkbox")).unwrap_err();
        assert_eq!(msg, "component `input` does not go on `<input type=\"checkbox\">`");
        assert!(fix.contains("`ui=\"checkbox\"` or `ui=\"switch\"`"), "{fix}");
        let (_, fix) = expand("checkbox", "input", None).unwrap_err();
        assert!(fix.contains("`ui=\"input\"`"), "{fix}");
        let (_, fix) = expand("input", "textarea", None).unwrap_err();
        assert!(fix.contains("use `textarea`"), "{fix}");
    }

    #[test]
    fn data_and_navigation_components() {
        let t = expand("datatable striped hover small sticky", "table", None).unwrap();
        assert_eq!(
            t.classes,
            vec![
                "ui-datatable",
                "ui-datatable-striped",
                "ui-datatable-hover",
                "ui-datatable-sm",
                "ui-datatable-sticky"
            ]
        );
        let s = expand("sort name", "th", None).unwrap();
        assert_eq!(s.arg.as_deref(), Some("name"));
        assert_eq!(s.attrs, vec![("scope", "col")]);
        let (msg, fix) = expand("sort", "th", None).unwrap_err();
        assert_eq!(msg, "`ui=\"sort\"` needs a column name");
        assert!(fix.contains("sort (...)"), "{fix}");
        let (msg, _) = expand("sort Name;", "th", None).unwrap_err();
        assert!(msg.contains("is not a column name"), "{msg}");
        assert_eq!(
            expand("paginator tasks", "nav", None).unwrap().arg.as_deref(),
            Some("tasks")
        );
        assert_eq!(
            expand("skeleton circle", "div", None).unwrap().attrs,
            vec![("aria-hidden", "true")]
        );
        assert!(expand("progress", "progress", None).unwrap().control);
        let (_, fix) = expand("stepper", "ol", None).unwrap_err();
        assert!(fix.starts_with("did you mean `steps`?"), "{fix}");
        let (_, fix) = expand("datatable", "div", None).unwrap_err();
        assert!(fix.contains("`<table>`"), "{fix}");
    }

    /// Interface riche, tranche 3 : deux composants de `<select>`, la vue
    /// en argument de `reference`, et les options qu'un agent essaie
    /// d'abord sur `select` qui mènent à eux.
    #[test]
    fn pickers() {
        let m = expand("multiselect fluid", "select", None).unwrap();
        assert_eq!(
            m.classes,
            ["ui-select", "ui-picker", "ui-multiselect", "ui-select-fluid"]
        );
        assert!(m.control);
        let r = expand("reference find_notes small", "select", None).unwrap();
        assert_eq!(r.arg.as_deref(), Some("find_notes"));
        assert_eq!(r.classes, ["ui-select", "ui-picker", "ui-reference", "ui-select-sm"]);
        let (msg, fix) = expand("reference", "select", None).unwrap_err();
        assert_eq!(msg, "`ui=\"reference\"` needs a view name");
        assert!(fix.contains("matches"), "{fix}");
        let (_, fix) = expand("select tags", "select", None).unwrap_err();
        assert!(
            fix.contains("ui=\\\"multiselect\\\"") || fix.contains("ui=\"multiselect\""),
            "{fix}"
        );
        let (_, fix) = expand("select search", "select", None).unwrap_err();
        assert!(fix.contains("ui=\"reference find_notes\""), "{fix}");
        let (_, fix) = expand("tags", "select", None).unwrap_err();
        assert!(fix.starts_with("did you mean `multiselect`?"), "{fix}");
        let (_, fix) = expand("lookup", "select", None).unwrap_err();
        assert!(fix.starts_with("did you mean `reference`?"), "{fix}");
        assert_eq!(ui_for_class("ui-picker-chip").as_deref(), Some("multiselect"));
    }

    #[test]
    fn distances() {
        assert_eq!(distance("outline", "outlined"), 1);
        assert_eq!(closest("secundary", ["secondary", "success"]), Some("secondary"));
        assert_eq!(closest("zzzz", ["secondary"]), None);
    }

    /// Rapport n° 50, B9, B12 : la casse seule propose le nom ; `dropdown`
    /// mène au menu, sauf sur un `<select>`.
    #[test]
    fn case_and_dropdown_suggestions() {
        assert_eq!(closest("BUTTON", ["badge", "button"]), Some("button"));
        assert_eq!(closest("P-4", ["m-4", "p-4"]), Some("p-4"));
        let fix = |ui: &str, el: &str| expand(ui, el, None).err().unwrap().1;
        assert!(fix("dropdown", "div").starts_with("did you mean `menu`?"));
        assert!(fix("dropdown", "select").starts_with("did you mean `select`?"));
        assert!(fix("BUTTON", "button").starts_with("did you mean `button`?"));
        assert!(fix("Modal", "dialog").starts_with("did you mean `dialog`?"));
        for (alias, target) in ALIASES {
            let name = target.split(' ').next().unwrap();
            assert!(component(name).is_some(), "{alias} → {target}");
        }
    }
}

//! Fiches des composants pour les agents (9 décembre 2026).
//!
//! Le catalogue que sert le MCP (`lingot://ui`, outil `ui_component`) tire
//! de `components` et de `scripts` tout ce qui s'y calcule : éléments,
//! `type` admis, options par groupe, attributs que Lingot pose, argument,
//! module et son poids. Ce fichier n'ajoute que ce que le code ne dit pas
//! sous une forme lisible : les règles de structure avec leur code, ce qui
//! est obligatoire, et un exemple. Les tests de `lingot-mcp` vérifient que
//! chaque composant a sa fiche, que chaque exemple passe `lingot check`, et
//! que retirer chaque élément obligatoire de l'exemple rend le code annoncé.

/// Un élément obligatoire de l'exemple.
pub struct Required {
    /// Ce que la fiche en dit.
    pub what: &'static str,
    /// Code rendu sans lui.
    pub code: &'static str,
    /// Texte exact de l'exemple dont le retrait (première occurrence)
    /// déclenche `code`.
    pub cut: &'static str,
}

/// La fiche d'un composant, hors ce que le code donne.
pub struct Guide {
    pub name: &'static str,
    pub required: &'static [Required],
    /// (code, règle), en français ; code vide : un conseil, rien n'est
    /// vérifié.
    pub rules: &'static [(&'static str, &'static str)],
    /// Gabarit d'exemple, dans le contexte de `lingot://ui`.
    pub example: &'static str,
}

const fn req(what: &'static str, code: &'static str, cut: &'static str) -> Required {
    Required { what, code, cut }
}

pub const GUIDES: &[Guide] = &[
    Guide {
        name: "button",
        required: &[
            req(
                "à icône seule : un nom (`<span ui=\"tooltip\">`, `<span class=\"sr-only\">` ou `aria-label`)",
                "E0518",
                "<span ui=\"tooltip\">Delete</span>",
            ),
            req("`<a>` : un `href`", "E0517", " href=\"/\""),
        ],
        rules: &[(
            "",
            "`<a href>` pour aller à une page, `<button>` pour envoyer un formulaire ou ouvrir un dialogue",
        )],
        example: "<button ui=\"button\"><svg ui=\"icon plus\"></svg> New note</button>\n<a ui=\"button outlined secondary\" href=\"/\">Cancel</a>\n<button ui=\"button text danger small\"><svg ui=\"icon trash\"></svg><span ui=\"tooltip\">Delete</span></button>",
    },
    Guide {
        name: "input",
        required: &[req(
            "avec `calendar` : `data-calendar-label`, nom de son bouton",
            "E0518",
            " data-calendar-label=\"Pick a date\"",
        )],
        rules: &[(
            "E0517",
            "`calendar` : `type=\"date\"`, `min` ≤ `max` littéraux, ni `step`, ni `lingot-live`",
        )],
        example: "<form lingot-action=\"add_note\">\n  <label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label>\n  <small ui=\"error\">Required.</small>\n  <label ui=\"label\">Due <input ui=\"input calendar\" type=\"date\" name=\"due\" data-calendar-label=\"Pick a date\"></label>\n  <button ui=\"button\">Add</button>\n</form>",
    },
    Guide {
        name: "textarea",
        required: &[],
        rules: &[
            ("E0518", "un seul champ par `<label>`"),
            (
                "E0518",
                "`markdown` : `data-markdown-labels`, 10 libellés séparés par `|` ; hors `lingot-live` ; rendu `{{markdown x}}` (`lingot://recettes/markdown`)",
            ),
        ],
        example: "<form lingot-action=\"add_note\" class=\"flex flex-col gap-3\">\n  <input type=\"hidden\" name=\"title\" value=\"Draft\">\n  <label ui=\"label\">Body <textarea ui=\"textarea fluid\" name=\"body\" rows=\"4\"></textarea></label>\n  <button ui=\"button\">Save</button>\n</form>",
    },
    Guide {
        name: "select",
        required: &[],
        rules: &[
            (
                "E0517",
                "`filter` : ni `multiple` (`ui=\"multiselect\"`), ni `size`, hors `lingot-live`",
            ),
            ("", "présélection : `{{#if}}` autour de `<option selected>`"),
        ],
        example: "<form lingot-action=\"add_note\" class=\"flex flex-col gap-3\">\n  <input type=\"hidden\" name=\"title\" value=\"Draft\">\n  <label ui=\"label\">Color\n    <select ui=\"select\" name=\"color\"><option value=\"gray\">Gray</option><option value=\"red\">Red</option><option value=\"blue\">Blue</option></select>\n  </label>\n  <button ui=\"button\">Save</button>\n</form>",
    },
    // Interface riche, tranche 3 (10 décembre 2026).
    Guide {
        name: "multiselect",
        required: &[
            req("`multiple`", "E0517", " multiple"),
            req(
                "`data-multiselect-labels` : retirer, aucun, un, `#` résultats",
                "E0518",
                " data-multiselect-labels=\"Remove|No match|1 match|# matches\"",
            ),
        ],
        rules: &[
            (
                "E0507",
                "paramètre `json = null`, la liste des `id` (`[3,8]`) : `lingot://recettes/selecteurs`",
            ),
            ("E0517", "hors `lingot-live`, sans `size`"),
        ],
        example: "<form lingot-action=\"link_notes\">\n  <label ui=\"label\">Notes\n    <select multiple ui=\"multiselect\" name=\"notes\" data-multiselect-labels=\"Remove|No match|1 match|# matches\">{{#each notes.rows as n}}<option value=\"{{n.id}}\">{{n.title}}</option>{{/each}}</select>\n  </label>\n  <button ui=\"button\">Link</button>\n</form>",
    },
    Guide {
        name: "reference",
        required: &[req(
            "`data-reference-labels` : aucun, un, `#` résultats, échec",
            "E0518",
            " data-reference-labels=\"None|1 match|# matches|Failed\"",
        )],
        rules: &[(
            "E0524",
            "vue : un `text` lu par `matches`, `select x.id, <texte non null> as label`, `limit` ≤ 50 ; l'action la relit pour l'`id` reçu : `check exists (select 1 from notes n where n.id = :id and n.owner = session.user_id) else 'not_found';`",
        )],
        example: "<form lingot-action=\"pin_note\">\n  <label ui=\"label\">Note\n    <select ui=\"reference find_notes\" name=\"id\" required data-reference-labels=\"None|1 match|# matches|Failed\"></select>\n  </label>\n  <button ui=\"button\">Pin</button>\n</form>",
    },
    Guide {
        name: "checkbox",
        required: &[],
        rules: &[(
            "E0503",
            "`name` : un paramètre `bool` de l'action ; décochée, elle envoie `false`",
        )],
        example: "<form lingot-action=\"add_note\" class=\"flex flex-col gap-3\">\n  <input type=\"hidden\" name=\"title\" value=\"Draft\">\n  <label ui=\"label\"><input ui=\"checkbox\" type=\"checkbox\" name=\"pinned\"> Pin to the top</label>\n  <button ui=\"button\">Save</button>\n</form>",
    },
    Guide {
        name: "radio",
        required: &[],
        rules: &[(
            "",
            "un `<label>` par bouton ; le groupe dans un `<fieldset>` avec sa `<legend>`",
        )],
        example: "<form lingot-action=\"add_note\" class=\"flex flex-col gap-3\">\n  <input type=\"hidden\" name=\"title\" value=\"Draft\">\n  <fieldset class=\"flex gap-4\">\n    <legend>Color</legend>\n    <label ui=\"label\"><input ui=\"radio\" type=\"radio\" name=\"color\" value=\"gray\" checked> Gray</label>\n    <label ui=\"label\"><input ui=\"radio\" type=\"radio\" name=\"color\" value=\"red\"> Red</label>\n  </fieldset>\n  <button ui=\"button\">Save</button>\n</form>",
    },
    Guide {
        name: "switch",
        required: &[],
        rules: &[(
            "E0503",
            "comme `checkbox` : un paramètre `bool`, `false` quand il est éteint",
        )],
        example: "<form lingot-action=\"add_note\" class=\"flex flex-col gap-3\">\n  <input type=\"hidden\" name=\"title\" value=\"Draft\">\n  <label ui=\"label\"><input ui=\"switch\" type=\"checkbox\" name=\"pinned\"> Pinned</label>\n  <button ui=\"button\">Save</button>\n</form>",
    },
    Guide {
        name: "file",
        required: &[],
        rules: &[(
            "E0503",
            "`name` : un paramètre `file` de l'action (`lingot://recettes/fichiers`)",
        )],
        example: "<form lingot-action=\"add_note\" class=\"flex flex-col gap-3\">\n  <input type=\"hidden\" name=\"title\" value=\"Scan\">\n  <label ui=\"label\">Scan <input ui=\"file fluid\" type=\"file\" name=\"scan\"></label>\n  <small ui=\"error\">PDF or image, 2 MB at most.</small>\n  <button ui=\"button\">Upload</button>\n</form>",
    },
    Guide {
        name: "label",
        required: &[req("un texte : il nomme le champ", "E0518", "Title ")],
        rules: &[(
            "E0518",
            "un seul champ par `<label>` ; ou `<label for=\"id\">` hors du champ",
        )],
        example: "<form lingot-action=\"add_note\">\n  <label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label>\n  <button ui=\"button\">Add</button>\n</form>",
    },
    Guide {
        name: "error",
        required: &[req(
            "juste après son champ `ui` au `name` littéral, dans un formulaire `lingot-action`",
            "E0518",
            "<label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label>",
        )],
        rules: &[(
            "E0518",
            "un par champ, avec un texte, ni `hidden` ni `aria-hidden`, ouvert et fermé dans le même bloc ; montré seulement si l'envoi échoue sur ce champ (`request.error_field`)",
        )],
        example: "<form lingot-action=\"add_note\" class=\"flex flex-col gap-3\">\n  <label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label>\n  <small ui=\"error\">{{#if request.error == 'title_length'}}Between 1 and 120 characters.{{else}}Check this field.{{/if}}</small>\n  <button ui=\"button\">Add</button>\n</form>",
    },
    Guide {
        name: "form",
        required: &[
            req("`lingot-action`", "E0517", " lingot-action=\"add_note\""),
            req("`data-form-offline`", "E0518", " data-form-offline=\"Offline.\""),
            req("`data-form-failed`", "E0518", " data-form-failed=\"Not sent.\""),
            req(
                "`data-form-expired`",
                "E0518",
                " data-form-expired=\"Session expired.\"",
            ),
        ],
        rules: &[
            ("E0517", "hors `lingot-live`, même inclus"),
            (
                "E0518",
                "`autosave` : `-saving`, `-saved`, `-conflict`, `-kept` ; facultatifs : `-gone`, `-too-large`",
            ),
            (
                "E0517",
                "`autosave` : `check ... status 409` sur une colonne que l'`update` écrit",
            ),
        ],
        example: "<form ui=\"form\" lingot-action=\"add_note\" data-form-offline=\"Offline.\" data-form-failed=\"Not sent.\" data-form-expired=\"Session expired.\">\n  <label ui=\"label\">Title <input ui=\"input\" name=\"title\"></label>\n  <button ui=\"button\">Add</button>\n</form>",
    },
    Guide {
        name: "message",
        required: &[],
        rules: &[(
            "E0517",
            "aspect selon les données : deux éléments dans `{{#if}}`/`{{else}}`, jamais `ui` interpolé",
        )],
        example: "{{#if request.error}}<div ui=\"message error\">The note was not saved: {{request.error}}.</div>{{/if}}\n<p ui=\"message secondary small\">Notes are private to your account.</p>",
    },
    Guide {
        name: "card",
        required: &[],
        rules: &[(
            "",
            "mise en page par classes : `flex flex-col gap-3` ; un titre, et `aria-labelledby` vers lui",
        )],
        example: "<section ui=\"card\" class=\"flex flex-col gap-3\" aria-labelledby=\"soon\">\n  <h2 id=\"soon\" class=\"text-lg font-semibold\">Due soon</h2>\n  <p class=\"text-surface-500 dark:text-surface-400\">Nothing this week.</p>\n</section>",
    },
    Guide {
        name: "tag",
        required: &[],
        rules: &[],
        example: "<span ui=\"tag success rounded\">Done</span> <span ui=\"tag warn\">Due today</span>",
    },
    Guide {
        name: "badge",
        required: &[],
        rules: &[],
        example: "<a ui=\"button text\" href=\"/\">Inbox <span ui=\"badge danger\">3</span></a>",
    },
    Guide {
        name: "avatar",
        required: &[
            req("`<img>` : `alt`", "E0520", " alt=\"Ada Lovelace\""),
            req("`<img>` : `width` et `height` entiers", "E0520", " width=\"48\""),
        ],
        rules: &[(
            "E0509",
            "`<img src>` : un fichier de `static/` qui existe ; l'exemple lit `static/ada.png`",
        )],
        example: "<span ui=\"avatar circle\">Ada</span>\n<img ui=\"avatar large circle\" src=\"/static/ada.png\" alt=\"Ada Lovelace\" width=\"48\" height=\"48\">",
    },
    Guide {
        name: "icon",
        required: &[],
        rules: &[
            (
                "E0517",
                "le nom d'abord, `<svg>` vide ; noms : `lingot://recettes/icones`",
            ),
            (
                "E0518",
                "décorative ; seule dans un bouton ou un lien, nomme-le (`ui=\"tooltip\"`, `sr-only`)",
            ),
        ],
        example: "<svg ui=\"icon check-circle large\" class=\"text-green-600\"></svg>\n<button ui=\"button\"><svg ui=\"icon plus\"></svg> New note</button>\n<svg ui=\"icon spinner spin\" aria-label=\"Loading\"></svg>",
    },
    Guide {
        name: "accordion",
        required: &[req(
            "un `<summary>` en premier",
            "E0517",
            "<summary>Who sees my notes?</summary>",
        )],
        rules: &[(
            "E0517",
            "le même `name` sur plusieurs panneaux : un seul ouvert à la fois",
        )],
        example: "<details ui=\"accordion\" name=\"faq\" open>\n  <summary>Who sees my notes?</summary>\n  <p>Only you.</p>\n</details>\n<details ui=\"accordion\" name=\"faq\">\n  <summary>Can I export them?</summary>\n  <p>Yes, as CSV.</p>\n</details>",
    },
    Guide {
        name: "tabs",
        required: &[req(
            "`<div>` : le même `name` sur chaque `<details>`",
            "E0517",
            " name=\"view\"",
        )],
        rules: &[(
            "E0517",
            "`<div>` : seulement des `<details>` à `<summary>`, un `open` ; `<nav aria-label>` : seulement des liens, l'actif `aria-current=\"page\"` ; pas de `{{> inclusion}}` entre les onglets",
        )],
        example: "<div ui=\"tabs\">\n  <details name=\"view\" open><summary>List</summary><p>All notes.</p></details>\n  <details name=\"view\"><summary>Pinned</summary><p>Pinned notes.</p></details>\n</div>",
    },
    Guide {
        name: "dialog",
        required: &[
            req("un `id` littéral", "E0517", " id=\"bye\""),
            req(
                "un nom : `aria-labelledby` vers son titre, ou `aria-label`",
                "E0518",
                " aria-labelledby=\"bye-t\"",
            ),
        ],
        rules: &[
            (
                "E0517",
                "hors `{{#each}}` : pour une ligne, sur la page de cette ligne ; pas d'`open`",
            ),
            (
                "E0501",
                "ouvert par `<button commandfor=\"id\" command=\"show-modal\">`, fermé par `command=\"close\"`",
            ),
        ],
        example: "<button ui=\"button danger outlined\" commandfor=\"bye\" command=\"show-modal\">Delete</button>\n<dialog ui=\"dialog\" id=\"bye\" aria-labelledby=\"bye-t\">\n  <h2 id=\"bye-t\">Delete all notes?</h2>\n  <p>This cannot be undone.</p>\n  <footer>\n    <button ui=\"button text secondary\" commandfor=\"bye\" command=\"close\">Cancel</button>\n    <button ui=\"button danger\" commandfor=\"bye\" command=\"close\">Delete</button>\n  </footer>\n</dialog>",
    },
    Guide {
        name: "drawer",
        required: &[
            req("un `id` littéral", "E0517", " id=\"filters\""),
            req(
                "un nom : `aria-labelledby` ou `aria-label`",
                "E0518",
                " aria-labelledby=\"filters-t\"",
            ),
        ],
        rules: &[(
            "E0501",
            "comme `dialog` : `commandfor` + `show-modal`, `close` ; hors `{{#each}}` (E0517)",
        )],
        example: "<button ui=\"button secondary\" commandfor=\"filters\" command=\"show-modal\"><svg ui=\"icon filter\"></svg> Filters</button>\n<dialog ui=\"drawer right\" id=\"filters\" aria-labelledby=\"filters-t\">\n  <h2 id=\"filters-t\">Filters</h2>\n  <form method=\"get\" action=\"/\" class=\"flex flex-col gap-3\">\n    <label ui=\"label\">Search <input ui=\"input fluid\" type=\"search\" name=\"q\" value=\"{{params.q}}\"></label>\n    <button ui=\"button fluid\">Apply</button>\n  </form>\n  <footer><button ui=\"button text fluid\" commandfor=\"filters\" command=\"close\">Close</button></footer>\n</dialog>",
    },
    Guide {
        name: "menu",
        required: &[req("un `id` littéral", "E0517", " id=\"me\"")],
        rules: &[(
            "E0517",
            "ouvert par `<button popovertarget=\"id\">` ; liens, boutons, `<p>` titres, `<hr>` ; hors `{{#each}}` : actions d'une ligne en liens dans la ligne",
        )],
        example: "<button ui=\"button text\" popovertarget=\"me\"><svg ui=\"icon user\"></svg> Account</button>\n<div ui=\"menu end\" id=\"me\">\n  <a href=\"/\"><svg ui=\"icon cog\"></svg> Settings</a>\n  <hr>\n  <form lingot-action=\"auth_logout\"><button>Sign out</button></form>\n</div>",
    },
    Guide {
        name: "popover",
        required: &[req("un `id` littéral", "E0517", " id=\"help\"")],
        rules: &[(
            "E0517",
            "ouvert par `<button popovertarget=\"id\">` ; Échap ou un clic ailleurs le ferme ; hors `{{#each}}`",
        )],
        example: "<button ui=\"button text\" popovertarget=\"help\"><svg ui=\"icon question-circle\"></svg> Help</button>\n<div ui=\"popover\" id=\"help\"><p class=\"text-sm\">Press N to add a note.</p></div>",
    },
    Guide {
        name: "tooltip",
        required: &[],
        rules: &[(
            "E0517",
            "enfant direct d'un `<button>` ou `<a>`, après son contenu ; son texte nomme ce bouton",
        )],
        example: "<button ui=\"button text secondary\"><svg ui=\"icon share-alt\"></svg><span ui=\"tooltip bottom\">Share</span></button>",
    },
    Guide {
        name: "toast",
        required: &[
            req("`sticky` : un `<dialog>` à `id`", "E0517", " id=\"offline\""),
            req(
                "`sticky` : un bouton `command=\"close\"`",
                "E0517",
                "<button ui=\"button text\" commandfor=\"offline\" command=\"close\">OK</button>",
            ),
        ],
        rules: &[(
            "",
            "après une action : `{{#if request.result.id}}` (son `return ... as id`)",
        )],
        example: "{{#if request.result.id}}<div ui=\"toast success\"><p>Note added.</p></div>{{/if}}\n<dialog ui=\"toast warn sticky\" id=\"offline\"><p>You are offline.</p><button ui=\"button text\" commandfor=\"offline\" command=\"close\">OK</button></dialog>",
    },
    Guide {
        name: "datatable",
        required: &[],
        rules: &[
            (
                "E0517",
                "`<thead>` et `<tbody>` ; lignes par `{{#each <chargement>.rows as r}}` ; `{{else}}` : une cellule `ui=\"empty\"`",
            ),
            ("E0522", "tri : `<th ui=\"sort col\">` ; pages : `ui=\"paginator\"`"),
            (
                "E0517",
                "`editable` : nommé ; `<td><form ui=\"form\">` (`lingot://recettes/tableau-editable`)",
            ),
            ("", "date lisible : `{{t 'cle' d=n.due}}`"),
        ],
        example: "<table ui=\"datatable striped\">\n  <thead><tr><th ui=\"sort title\">Title</th><th>Due</th></tr></thead>\n  <tbody>{{#each notes.rows as n}}<tr><td>{{n.title}}</td><td>{{n.due}}</td></tr>\n  {{else}}<tr><td colspan=\"2\" ui=\"empty\">None.</td></tr>{{/each}}</tbody>\n</table>",
    },
    Guide {
        name: "sort",
        required: &[req(
            "dans le `<thead>` d'un `ui=\"datatable\"` du même gabarit",
            "E0517",
            "<table ui=\"datatable\">",
        )],
        rules: &[
            (
                "E0517",
                "hors `{{#each}}`, une par colonne, seulement le texte de la colonne",
            ),
            (
                "E0522",
                "la vue déclare la colonne dans `sort (...)` ; la page déclare `sort text = null` et passe `sort => :sort`",
            ),
            (
                "",
                "`null` compte comme la plus grande valeur : en fin de liste sur `?sort=col`, en tête sur `?sort=-col`",
            ),
        ],
        example: "<table ui=\"datatable\">\n  <thead><tr><th ui=\"sort title\">Title</th><th>Color</th></tr></thead>\n  <tbody>{{#each notes.rows as n}}<tr><td>{{n.title}}</td><td>{{n.color}}</td></tr>{{/each}}</tbody>\n</table>",
    },
    Guide {
        name: "paginator",
        required: &[
            req("un nom : `aria-label`", "E0518", " aria-label=\"Pages\""),
            req("`<a rel=\"next\">` avec un texte", "E0517", "<a rel=\"next\">Next</a>"),
        ],
        rules: &[
            (
                "E0517",
                "seulement `<a rel=\"first\">`, `<a rel=\"prev\">`, `<a rel=\"next\">`, sans `href` (Lingot l'écrit)",
            ),
            (
                "E0522",
                "chargement d'une vue `page n`, à qui la page passe `cursor => :cursor` ; pas de `prev` pour une vue de recherche ou de distance",
            ),
        ],
        example: "{{#each notes.rows as n}}<p>{{n.title}}</p>{{/each}}\n<nav ui=\"paginator notes\" aria-label=\"Pages\"><a rel=\"first\">First</a><a rel=\"prev\">Previous</a><a rel=\"next\">Next</a></nav>",
    },
    Guide {
        name: "empty",
        required: &[],
        rules: &[(
            "E0517",
            "jamais dans le corps d'un `{{#each}}` : dans son `{{else}}`, ou hors boucle ; dans un tableau, `<td colspan=\"n\" ui=\"empty\">` ouvert et fermé dans le même bloc",
        )],
        example: "<ul class=\"flex flex-col gap-2\">\n  {{#each notes.rows as n}}<li>{{n.title}}</li>\n  {{else}}<li ui=\"empty\"><svg ui=\"icon inbox xlarge\"></svg><p>No note yet.</p><a ui=\"button outlined small\" href=\"/\">Write the first one</a></li>{{/each}}\n</ul>",
    },
    Guide {
        name: "breadcrumb",
        required: &[req("un nom : `aria-label`", "E0518", " aria-label=\"Breadcrumb\"")],
        rules: &[(
            "E0517",
            "un `<ol>` de liens ; la page courante `aria-current=\"page\"` ; pas d'inclusion",
        )],
        example: "<nav ui=\"breadcrumb\" aria-label=\"Breadcrumb\">\n  <ol><li><a href=\"/\">Notes</a></li><li><span aria-current=\"page\">Settings</span></li></ol>\n</nav>",
    },
    Guide {
        name: "steps",
        required: &[req(
            "une étape courante `aria-current=\"step\"`",
            "E0517",
            " aria-current=\"step\"",
        )],
        rules: &[("E0517", "un `<li>` par étape, un lien ou un texte ; pas d'inclusion")],
        example: "<ol ui=\"steps\">\n  <li><a href=\"/\">Account</a></li>\n  <li aria-current=\"step\">Profile</li>\n  <li>Done</li>\n</ol>",
    },
    Guide {
        name: "progress",
        required: &[req("un libellé", "E0518", "Upload ")],
        rules: &[("", "sans `value` : en cours, animée")],
        example: "<label ui=\"label\">Upload <progress ui=\"progress\" value=\"40\" max=\"100\"></progress></label>",
    },
    Guide {
        name: "meter",
        required: &[req("un libellé", "E0518", "Storage ")],
        rules: &[(
            "",
            "`value min max low high optimum` : vert dans la zone `optimum`, puis ambre, puis rouge",
        )],
        example: "<label ui=\"label\">Storage <meter ui=\"meter\" value=\"0.7\" low=\"0.6\" high=\"0.9\" optimum=\"0.2\"></meter></label>",
    },
    Guide {
        name: "skeleton",
        required: &[],
        rules: &[(
            "E0517",
            "vide : ni texte, ni élément, ni `tabindex`, `role` ou `aria-*` ; taille par classes (`h-4 w-48`)",
        )],
        example: "<div class=\"flex items-center gap-3\">\n  <div ui=\"skeleton circle\" class=\"h-10 w-10\"></div>\n  <div ui=\"skeleton text\" class=\"h-4 w-48\"></div>\n</div>",
    },
    Guide {
        name: "map",
        required: &[
            req("un nom : `aria-label`", "E0518", " aria-label=\"Places\""),
            req(
                "ses textes : `data-map-labels` (zoom avant, zoom arrière, fermer, nombre de lieux)",
                "E0518",
                " data-map-labels=\"Zoom in|Zoom out|Close|# places\"",
            ),
            req(
                "un lieu au moins : `<a href data-lat data-lon>`",
                "E0546",
                " data-lat=\"48.85\" data-lon=\"2.35\"",
            ),
        ],
        rules: &[
            (
                "E0545",
                "`[map]` dans `lingot.toml` : `tiles` (`https://.../{z}/{x}/{y}.png`) et `attribution` ; aucun serveur de tuiles par défaut",
            ),
            (
                "E0521",
                "Leaflet 1.9.4 embarqué : monter `[ui] max_js_bytes = 170000` et `max_js_gzip_bytes = 52000`",
            ),
            (
                "E0546",
                "`search` : la page déclare `south`, `west`, `north`, `east` (`decimal`, défaut `null`), relus quand la carte bouge",
            ),
            (
                "",
                "la liste reste lisible sans JavaScript ; `data-map-view=\"lat,lon,zoom\"` fixe la vue de départ",
            ),
        ],
        example: "<div ui=\"map\" aria-label=\"Places\" data-map-labels=\"Zoom in|Zoom out|Close|# places\">\n  <ul>{{#each notes.rows as n}}<li><a href=\"/?q={{n.title}}\" data-lat=\"48.85\" data-lon=\"2.35\">{{n.title}}</a></li>{{/each}}</ul>\n</div>",
    },
    Guide {
        name: "sidenav",
        required: &[req("un nom : `aria-label`", "E0518", " aria-label=\"Sections\"")],
        rules: &[(
            "E0517",
            "des liens (l'actif `aria-current=\"page\"`), des `<p>` titres, des `<hr>` ; pas d'inclusion",
        )],
        example: "<nav ui=\"sidenav\" aria-label=\"Sections\">\n  <p>Notes</p>\n  <a href=\"/\" aria-current=\"page\">All</a>\n  <a href=\"/?q=pinned\">Pinned</a>\n  <hr>\n  <a href=\"/login\">Account</a>\n</nav>",
    },
];

/// La fiche d'un composant.
pub fn guide(name: &str) -> Option<&'static Guide> {
    GUIDES.iter().find(|g| g.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::COMPONENTS;

    /// Chaque composant a sa fiche, et une seule ; dans l'ordre du code.
    #[test]
    fn every_component_has_one_guide() {
        let guides: Vec<&str> = GUIDES.iter().map(|g| g.name).collect();
        let components: Vec<&str> = COMPONENTS.iter().map(|c| c.name).collect();
        assert_eq!(guides, components);
        for g in GUIDES {
            assert!(
                g.example.contains(&format!("ui=\"{}", g.name)),
                "{}: the example does not use the component",
                g.name
            );
            for r in g.required {
                assert!(
                    g.example.contains(r.cut),
                    "{}: `{}` is not in the example",
                    g.name,
                    r.cut
                );
            }
        }
    }
}

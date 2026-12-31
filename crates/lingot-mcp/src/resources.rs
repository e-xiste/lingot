//! Ressources du serveur MCP : le cœur (`lingot://spec`), les références par
//! sujet (`lingot://ref/<sujet>`), l'application d'exemple, les recettes et
//! les fiches d'erreur. Tout est compilé dans le binaire.
//!
//! Chaque ressource a son plafond ([`cap`]) : une valeur par défaut selon sa
//! famille, relevable ici, ressource par ressource ([`CAPS`]). Le seul budget
//! commun est celui du chemin de démarrage ([`startup_bytes`]) : ce qu'un
//! agent lit forcément avant d'écrire sa première ligne.

/// Langue de la documentation servie (issue #16) : le français par défaut,
/// l'anglais par `lingot mcp --lang en`. Les URI ne changent pas ; une
/// ressource sans traduction est servie en français.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Fr,
    En,
}

impl Lang {
    /// `fr` ou `en`.
    pub fn parse(s: &str) -> Option<Lang> {
        match s {
            "fr" => Some(Lang::Fr),
            "en" => Some(Lang::En),
            _ => None,
        }
    }
}

pub struct Resource {
    pub uri: String,
    pub name: &'static str,
    pub description: &'static str,
    pub text: String,
}

const SPEC: &str = include_str!("../resources/spec.md");
const ERRORS: &str = include_str!("../resources/erreurs.txt");
const SPEC_EN: &str = include_str!("../resources/en/spec.md");
const ERRORS_EN: Option<&str> = Some(include_str!("../resources/en/erreurs.txt"));

/// Traductions anglaises (issue #16), même nom que la française :
/// (nom, description, texte).
const REFS_EN: &[(&str, &str, &str)] = &[
    (
        "donnees",
        "Reference, data: file type, history, function, columns, parameter defaults",
        include_str!("../resources/en/ref/donnees.md"),
    ),
    (
        "vues",
        "Reference, views: joins, aggregates, sorting, array, nested object, total per row, check, generate_series, scan, refused, performance",
        include_str!("../resources/en/ref/vues.md"),
    ),
    (
        "expressions",
        "Reference, expressions: functions, contains, case, arithmetic, interval, extract, text",
        include_str!("../resources/en/ref/expressions.md"),
    ),
    (
        "actions",
        "Reference, actions: let, on conflict, counted rows, redirect, error codes, built-in auth_* actions",
        include_str!("../resources/en/ref/actions.md"),
    ),
    (
        "acces",
        "Reference, access policies: allowed writes (E0305), unscoped, roles, 403",
        include_str!("../resources/en/ref/acces.md"),
    ),
    (
        "pages",
        "Reference, pages: query parameters, load ... or, layout ... load, reserved paths, download",
        include_str!("../resources/en/ref/pages.md"),
    ),
    (
        "gabarits",
        "Reference, templates and forms: request.* paths, forbidden things, a form's error and input",
        include_str!("../resources/en/ref/gabarits.md"),
    ),
    (
        "api",
        "Reference, JSON API: parameters, responses, errors, returns, rows only, several views on one route",
        include_str!("../resources/en/ref/api.md"),
    ),
];
const RECIPES_EN: &[(&str, &str, &str)] = &[
    (
        "exploitation",
        "Serve, import CSV files, try over HTTP",
        include_str!("../resources/en/recettes/exploitation.md"),
    ),
    (
        "essais",
        "Tests declared in Lingot and lingot test: as, at, do, see, get, expect, seed",
        include_str!("../resources/en/recettes/essais.md"),
    ),
    (
        "deploiement",
        "Deploy in a container: Dockerfile, lingot check at build time, migration, /_lingot/health, hot backup",
        include_str!("../resources/en/recettes/deploiement.md"),
    ),
    (
        "production",
        "Go to production: behind Caddy, native TLS, update without downtime (SIGUSR2), systemd unit",
        include_str!("../resources/en/recettes/production.md"),
    ),
    (
        "supervision",
        "Monitor production: lingot monitor, lingot logs, /_lingot/monitor, alerts",
        include_str!("../resources/en/recettes/supervision.md"),
    ),
    (
        "interface",
        "Interface: [ui], components ui=\"button\", Tailwind 4 classes, labels and field errors, budgets",
        include_str!("../resources/en/recettes/interface.md"),
    ),
    (
        "interface-riche",
        "Interface without JavaScript: dialog, drawer, menu, popover, tabs, accordion, tooltip, notification; filtered list",
        include_str!("../resources/en/recettes/interface-riche.md"),
    ),
    (
        "formulaire-direct",
        "Form without reload ui=\"form\", validation when leaving a field, autosave with version and 409 conflict",
        include_str!("../resources/en/recettes/formulaire-direct.md"),
    ),
    (
        "tableau-editable",
        "Table editable like a spreadsheet, ui=\"datatable editable\": one cell, one ui=\"form\" form, keyboard, version per row",
        include_str!("../resources/en/recettes/tableau-editable.md"),
    ),
    (
        "markdown",
        "Formatted text: restricted Markdown stored as text, escaped rendering {{markdown x}}, field ui=\"textarea markdown\" with toolbar and preview",
        include_str!("../resources/en/recettes/markdown.md"),
    ),
    (
        "selecteurs",
        "Multiple choice ui=\"multiselect\" to a json parameter, reference by search ui=\"reference <view>\" to an id, without loading the whole table",
        include_str!("../resources/en/recettes/selecteurs.md"),
    ),
    (
        "ecran-crud",
        "A polished CRUD screen, end to end: form and its error, notification, sorted and paged table, empty state, confirmation dialog",
        include_str!("../resources/en/recettes/ecran-crud.md"),
    ),
    (
        "tableau",
        "Data table: declared sort (...), pagination, breadcrumb, steps, progress, date picker",
        include_str!("../resources/en/recettes/tableau.md"),
    ),
    (
        "icones",
        "Icons: <svg ui=\"icon name\">, options, accessibility, names from a to d",
        include_str!("../resources/en/recettes/icones.md"),
    ),
    (
        "icones-suite",
        "Icons: names from e to w",
        include_str!("../resources/en/recettes/icones-suite.md"),
    ),
    (
        "traductions",
        "Several languages: catalogues messages/<code>.toml, {{t 'key'}}, plurals, dates and numbers, choosing the language",
        include_str!("../resources/en/recettes/traductions.md"),
    ),
    (
        "site",
        "Public site: language in the path (/en/...), hreflang, cached pages, public/ files at the root, sitemap",
        include_str!("../resources/en/recettes/site.md"),
    ),
    (
        "migrations",
        "Change the schema of a filled database: lingot migrate, migrate declarations",
        include_str!("../resources/en/recettes/migrations.md"),
    ),
    (
        "effets",
        "Call an external service (e-mail, API): effect, perform, retries, secrets",
        include_str!("../resources/en/recettes/effets.md"),
    ),
    (
        "decimaux",
        "Prices, rates, measures: the exact type decimal(s), round, division",
        include_str!("../resources/en/recettes/decimaux.md"),
    ),
    (
        "json",
        "JSON documents: json type, reading a field, JSON response of an external service",
        include_str!("../resources/en/recettes/json.md"),
    ),
    (
        "flux",
        "Ingest a partner feed: one row per element of a JSON array (json_each)",
        include_str!("../resources/en/recettes/flux.md"),
    ),
    (
        "upsert",
        "Update the row already present under the same unique key: on conflict (k) do update",
        include_str!("../resources/en/recettes/upsert.md"),
    ),
    (
        "lots",
        "Write or delete thousands of rows without holding back the other writes: in batches",
        include_str!("../resources/en/recettes/lots.md"),
    ),
    (
        "pagination",
        "Paged view, \"next page\" link, filters kept",
        include_str!("../resources/en/recettes/pagination.md"),
    ),
    (
        "partage",
        "Members table, read and write predicates, policies",
        include_str!("../resources/en/recettes/partage.md"),
    ),
    (
        "roles",
        "Application with roles (administrator, staff, client): proven global role without unscoped, inviting a third party by token",
        include_str!("../resources/en/recettes/roles.md"),
    ),
    (
        "code",
        "One-time code: random_code(n), attempts counted without check, expiry",
        include_str!("../resources/en/recettes/code.md"),
    ),
    (
        "debit",
        "Rate limit declared in the policy: limit n [failures] per interval, per address or per account, 429 and Retry-After",
        include_str!("../resources/en/recettes/debit.md"),
    ),
    (
        "agregats",
        "Counters per group with count(...) filter and left join",
        include_str!("../resources/en/recettes/agregats.md"),
    ),
    (
        "collections",
        "array(select ...) for nested rows",
        include_str!("../resources/en/recettes/collections.md"),
    ),
    (
        "formulaires",
        "Action, form, error displayed, result read once",
        include_str!("../resources/en/recettes/formulaires.md"),
    ),
    (
        "api",
        "expose, token, shapes of responses and errors",
        include_str!("../resources/en/recettes/api.md"),
    ),
    (
        "auth",
        "Sign-up and login pages with the built-in actions",
        include_str!("../resources/en/recettes/auth.md"),
    ),
    (
        "oidc",
        "Login through an identity provider (OIDC): [oidc.<name>] in lingot.toml, link /_lingot/oidc/<name>/start",
        include_str!("../resources/en/recettes/oidc.md"),
    ),
    (
        "visiteur",
        "Rows tied to a browser without an account (cart, proposals): session.visitor, column default session.visitor, policy judged for any visitor",
        include_str!("../resources/en/recettes/visiteur.md"),
    ),
    (
        "comptes",
        "Sign-up with a profile, login with a redirect according to the role (auth_signup, auth_login inside an action)",
        include_str!("../resources/en/recettes/comptes.md"),
    ),
    (
        "mot-de-passe",
        "Password forgotten or changed: random_token(), auth_set_password",
        include_str!("../resources/en/recettes/mot-de-passe.md"),
    ),
    (
        "operateur",
        "operator policy, secret header, full journeys, fixed clock, scheduling",
        include_str!("../resources/en/recettes/operateur.md"),
    ),
    (
        "fichiers",
        "Uploaded file: file type, form, list, download",
        include_str!("../resources/en/recettes/fichiers.md"),
    ),
    (
        "images",
        "Uploaded image displayed in a page: download ... as image, <img src>, cache",
        include_str!("../resources/en/recettes/images.md"),
    ),
    (
        "stockage",
        "File storage: local or S3 object store, quotas, garbage collection, backup, migration",
        include_str!("../resources/en/recettes/stockage.md"),
    ),
    (
        "exports",
        "CSV export of a list view (download ... as csv), printable document (@media print stylesheet)",
        include_str!("../resources/en/recettes/exports.md"),
    ),
    (
        "listes",
        "Catalogue and administration list with scan (...), contains search, total per day",
        include_str!("../resources/en/recettes/listes.md"),
    ),
    (
        "creneaux",
        "Free slots of a day: generate_series (view or array) and bounded not exists",
        include_str!("../resources/en/recettes/creneaux.md"),
    ),
    (
        "api-contrat",
        "JSON contract: nested objects (as object.key), an action's response through a view (returns), renamed error codes ([api.errors])",
        include_str!("../resources/en/recettes/api-contrat.md"),
    ),
    (
        "gabarit-commun",
        "Current user and menu in the shared layout: layout ... load",
        include_str!("../resources/en/recettes/gabarit-commun.md"),
    ),
    (
        "direct",
        "Page updated live, without reload: lingot-live attribute",
        include_str!("../resources/en/recettes/direct.md"),
    ),
    (
        "verifications",
        "Refuse a parameter in a view: check ... else 'code' [status n] before the select",
        include_str!("../resources/en/recettes/verifications.md"),
    ),
    (
        "historique",
        "History of a row with its authors: table ... with history, view on history(t)",
        include_str!("../resources/en/recettes/historique.md"),
    ),
    (
        "recherche",
        "Full-text search: matches(x.col, ..., :q), order by rank desc or id desc, bounded by the policy",
        include_str!("../resources/en/recettes/recherche.md"),
    ),
    (
        "geo",
        "Geographic search: within(x.lat, x.lon, :lat, :lon, :km) by distance, inside(...) for a map rectangle",
        include_str!("../resources/en/recettes/geo.md"),
    ),
    (
        "modules-client",
        "The application's JavaScript: client/<name>.js and the lingot-module host, a load's data as JSON, lingot.read, lingot.act, [client] hosts",
        include_str!("../resources/en/recettes/modules-client.md"),
    ),
    (
        "carte",
        "Map ui=\"map\" (embedded Leaflet): [map] tiles and attribution, places <a data-lat data-lon>, search tied to inside(...)",
        include_str!("../resources/en/recettes/carte.md"),
    ),
    (
        "extensions",
        "Business code in Rust: extern function ... from \"m.wasm\", call let v = f(args) in an action, bounds and [extensions], where the call runs",
        include_str!("../resources/en/recettes/extensions.md"),
    ),
    (
        "extensions-kit",
        "Write an extension module: lingot ext new, lingot ext build, ordinary Rust functions and export!, json and csv helpers",
        include_str!("../resources/en/recettes/extensions-kit.md"),
    ),
    (
        "extensions-fichiers",
        "File passed to a module, file produced stored in a file column, export of a view through download ... through",
        include_str!("../resources/en/recettes/extensions-fichiers.md"),
    ),
    (
        "extensions-vues",
        "Extension function called per row in a view: select f(x.col, :p) as v, allowed place, cost per row returned, view_fuel",
        include_str!("../resources/en/recettes/extensions-vues.md"),
    ),
    (
        "extensions-module",
        "Extension module without the kit or in another language: bare calling convention, text/json/file glue, wasm32-unknown-unknown",
        include_str!("../resources/en/recettes/extensions-module.md"),
    ),
    (
        "gabarits",
        "Templates: partial receiving a row, date in words, #word and @name links, < > comparisons, current tab",
        include_str!("../resources/en/recettes/gabarits.md"),
    ),
    (
        "fonctions",
        "Built-in functions and returned type (only returns a bool), reserved names, file present or optional",
        include_str!("../resources/en/recettes/fonctions.md"),
    ),
    (
        "mentions",
        "Notify the accounts named by their name or identifier in a JSON array (json_each, unscoped)",
        include_str!("../resources/en/recettes/mentions.md"),
    ),
    (
        "fil",
        "Paged news feed: merged page (posts of those I follow, no write at publication), filtered again; reused columns (columns)",
        include_str!("../resources/en/recettes/fil.md"),
    ),
];

/// La version anglaise d'une référence ou d'une recette, si elle existe.
fn english(
    list: &'static [(&'static str, &'static str, &'static str)],
    slug: &str,
) -> Option<&'static (&'static str, &'static str, &'static str)> {
    list.iter().find(|r| r.0 == slug)
}

/// Les noms des références et recettes déjà traduites, pour les essais.
pub fn translated() -> (Vec<&'static str>, Vec<&'static str>) {
    (
        REFS_EN.iter().map(|r| r.0).collect(),
        RECIPES_EN.iter().map(|r| r.0).collect(),
    )
}

/// Références par sujet : ce que le cœur ne dit pas, lu à la demande.
/// (nom, description, texte)
const REFS: &[(&str, &str, &str)] = &[
    (
        "donnees",
        "Référence, données : type file, historique, function, columns, défauts de paramètre",
        include_str!("../resources/ref/donnees.md"),
    ),
    (
        "vues",
        "Référence, vues : jointures, agrégats, tri, array, objet imbriqué, total par ligne, check, generate_series, scan, refusés, performance",
        include_str!("../resources/ref/vues.md"),
    ),
    (
        "expressions",
        "Référence, expressions : fonctions, contains, case, calculs, interval, extract, texte",
        include_str!("../resources/ref/expressions.md"),
    ),
    (
        "actions",
        "Référence, actions : let, on conflict, lignes comptées, redirect, codes d'erreur, actions intégrées auth_*",
        include_str!("../resources/ref/actions.md"),
    ),
    (
        "acces",
        "Référence, règles d'accès : écritures admises (E0305), unscoped, rôles, 403",
        include_str!("../resources/ref/acces.md"),
    ),
    (
        "pages",
        "Référence, pages : paramètres de requête, load ... or, layout ... load, chemins réservés, download",
        include_str!("../resources/ref/pages.md"),
    ),
    (
        "gabarits",
        "Référence, gabarits et formulaires : chemins request.*, interdits, erreur et saisie d'un formulaire",
        include_str!("../resources/ref/gabarits.md"),
    ),
    (
        "api",
        "Référence, API JSON : paramètres, réponses, erreurs, returns, rows only, plusieurs vues sur une route",
        include_str!("../resources/ref/api.md"),
    ),
];

/// Plafond par défaut, en octets, selon la famille de la ressource.
const CAP_REF: usize = 6_000;
const CAP_RECIPE: usize = 2_000;
const CAP_SHEET: usize = 1_000;

/// Plafonds déclarés, ressource par ressource : (URI, octets, raison). Une
/// ressource qui a besoin de place la prend ici ; on ne retire pas une
/// précision pour tenir un plafond, et un sujet ne paie pas pour un autre.
pub const CAPS: &[(&str, usize, &str)] = &[
    (
        "lingot://recettes/auth",
        2_200,
        "la durée de session déclarée (`[auth] session_days`) : issue #6",
    ),
    (
        "lingot://spec",
        12_200,
        "le cœur : modèle, syntaxe minimale, index ; le détail va dans une référence. 23 décembre 2026 (issue #5) : l'index cite chaque recette, `recettes/visiteur` comprise ; 29 décembre 2026 (#17) : `recettes/deploiement` ; (#15) : `recettes/essais`",
    ),
    (
        "lingot://exemples/notes",
        15_000,
        "une application entière, tous fichiers",
    ),
    (
        "lingot://ui",
        6_300,
        "une ligne par composant ; 14 décembre 2026 : la ligne du graphique et sa vue dans le contexte des exemples",
    ),
    (
        "lingot://ui/composants/chart",
        2_500,
        "rapport n° 70 : les éléments de phrase et `<template>` où un graphique est refusé ; rapport n° 69 : où un graphique se place, ce que devient une ligne à valeur `null`, le code des options (E0517) et la largeur propre, quatre choses que l'agent testeur a trouvées par l'erreur ou par un dessin vide ; six types, trois attributs du point, les textes, la borne et ce que la vue doit faire (grouper, ordonner) : sans eux un agent ne peut pas écrire le graphique",
    ),
    (
        "lingot://ui/composants/scheduler",
        1_600,
        "tranche 6 : quatre attributs lus par Lingot, les paramètres de la page et la forme de la vue ; sans eux un agent ne peut pas écrire l'agenda. Rapport n° 64 : le huitième texte, la fin avant le début, « +N » au-delà de quatre de front",
    ),
    (
        "lingot://ui/composants/password",
        1_200,
        "rapport n° 64 : la jauge est indicative, pas de `value`, pas de formulaire GET ; sans ces lignes un agent écrit un mot de passe dans la page ou dans l'adresse",
    ),
    (
        "lingot://ui/composants/inputotp",
        1_200,
        "rapport n° 65 : le code part par un formulaire d'action ; sans cette ligne un agent l'écrit dans un formulaire GET, et le code va dans l'adresse. Banc n° 3 : la fiche nomme `random_code` et la recette des essais comptés, que l'agent a cherchés ailleurs",
    ),
    ("lingot://ui/classes", 6_000, "les familles d'utilitaires"),
    ("lingot://ref/vues", 8_000, "le sujet le plus vaste du langage"),
    (
        "lingot://erreurs/E0212",
        1_200,
        "banc n° 4 : le curseur propre à la deuxième liste paginée d'une page (`<liste>_cursor`)",
    ),
    (
        "lingot://recettes/debit",
        3_500,
        "30 décembre 2026 (#44) : le champ piège d'un formulaire public, à côté de la limite. banc n° 4 : la syntaxe, ce qui est compté, les deux réponses (429, retour au formulaire) et ce que la limite ne couvre pas tiennent en une lecture. Rapport n° 70 : ce qui est garanti exactement (compte par périodes, préfixes quand la table est pleine, simultanéité de `failures`, 401 non compté) ; la recette promettait plus que le compteur ne tenait",
    ),
    (
        "lingot://recettes/agregats",
        2_500,
        "20 décembre 2026 (issue #29) : l'index compté ; sans cette ligne un agent tient des compteurs à la main dans ses actions, et les désynchronise",
    ),
    (
        "lingot://recettes/effets",
        2_550,
        "30 décembre 2026 (Fil v0.1) : `[effects] timeout_seconds`, réglage existant que l'agent n'a pas trouvé, et `{origin:MAIL}` seul pour une URL entière dans l'environnement. 24 décembre 2026 (issue #12) : l'origine lue dans l'environnement et les reprises constantes ; sans elles l'agent de Fil a recopié l'application pour changer d'URL et contourné les reprises par une table et une planification",
    ),
    (
        "lingot://recettes/api",
        2_650,
        "30 décembre 2026 (#43, Notes v0.4) : `when` sur `expose`, une route qui choisit sa vue par `?q=`. 29 décembre 2026 (Notes v0.2 et v0.3) : trois refus que deux agents neufs ont manqués de la même façon (clé exigée, `PATCH {}`, 404 par `else not_found`). 24 décembre 2026 (issue #11) : la méthode `patch` et le renvoi vers la modification partielle ; sans lui l'agent de Notes ne savait pas qu'un champ omis se distingue de `null`",
    ),
    (
        "lingot://recettes/fonctions",
        2_500,
        "30 décembre 2026 : `chr(10)`, seule voie pour un saut de ligne (Réservations v0.1 écrivait ses e-mails sur une ligne) ; `trim_ascii` et `only_alnum`, que cinq agents de Notes sur cinq avaient écrits en module. 27 décembre 2026 : `replace`, `substring`, `split_part`, `strpos` et leurs deux cas aux bornes ; la liste des noms pris doit rester entière (E0207)",
    ),
    (
        "lingot://recettes/site",
        2_900,
        "30 décembre 2026 (site zockerfux) : `sitemap <vue>` pour les pages à paramètre, le `canonical` dès `[seo] origin`, l'image de partage tirée d'un fichier du site et `{{#jsonld}}`. 26 décembre 2026 : où se rend `404.html` sans page de connexion ; l'agent neuf d'Atlas v03 nommait une fausse `login_page` pour l'obtenir",
    ),
    (
        "lingot://recettes/pagination",
        2_800,
        "30 décembre 2026 (#44, site zockerfux) : `next_page` et `prev_page`, pour un lien à adresse stable qu'un moteur indexe. 26 décembre 2026 : numéro ou tri refusé suivant `else` (douze vues générées par l'agent neuf d'Atlas faute de le savoir) ; 23 décembre 2026 (issue #4, rapport n° 83) : la page N d'une liste filtrée et sa forme exacte ; sans elle l'agent du POC, qui n'a que le MCP, précalcule des positions (Atlas)",
    ),
    (
        "lingot://recettes/api-contrat",
        2_100,
        "23 décembre 2026 (issue #35) : la liste entière des clés de `[api.errors]`, `no_browser` compris ; une clé absente de la recette, et l'agent la croit refusée ou en invente une",
    ),
    (
        "lingot://recettes/listes",
        2_500,
        "15 décembre 2026 : la forme de `contains` que l'index de trigrammes sert et la note de `lingot check` ; sans elles un agent écrit une recherche qui lit toute la table (Réservations : 12 requêtes par seconde). 23 décembre 2026 (issue #4) : la page N d'une liste filtrée ; sans cette ligne un agent précalcule des positions qui ne valent que sans filtre (Atlas)",
    ),
    (
        "lingot://recettes/gabarits",
        2_450,
        "26 décembre 2026 : `{{number}}`, après deux agents neufs d'Atlas qui ont écrit leur propre groupement par milliers (et manqué l'espace insécable) ; 15 décembre 2026 : `{{money}}` ; sans lui un agent double chaque vue de page pour mettre un montant en forme",
    ),
    (
        "lingot://recettes/recherche",
        2_700,
        "31 décembre 2026 (#46) : compte et page en une réponse, servis par l'index, faute desquels l'agent d'Atlas v0.4 lisait la table à chaque terme ; banc n° 4 : résultats et liste paginée dans la même page, un curseur par liste",
    ),
    (
        "lingot://recettes/images",
        2_200,
        "banc n° 4 : un PNG opaque ressort en JPEG, ce qu'un essai doit attendre",
    ),
    (
        "lingot://recettes/fil",
        2_700,
        "la règle des vues dérivées (même prédicat partout), avec son exemple : banc n° 2 ; la déclaration `unguarded` et ce que la note voit : rapport n° 62",
    ),
    (
        "lingot://recettes/exports",
        2_450,
        "31 décembre 2026 (#46) : `max_exports` et `max_exports_per_client` ; 28 décembre 2026 (issue #38) : `as json`, `max n`, `as csv plain` et `sort => :sort`, faute desquels l'agent d'Atlas v0.3 a écrit un module Rust de 215 lignes",
    ),
    (
        "lingot://recettes/deploiement",
        2_150,
        "29 décembre 2026 (#17) : la chaîne entière (image, arrêt, migration, lancement, santé, import, sauvegarde), vérifiée commande par commande sur examples/notes ; la couper renverrait l'agent chercher dans trois recettes",
    ),
    (
        "lingot://recettes/exploitation",
        4_850,
        "31 décembre 2026 (#14) : `lingot version` et `lingot upgrade`, ce qu'un agent fait en recevant un nouveau binaire. 30 décembre 2026 (#44) : `lingot serve --host=127.0.0.1` derrière un mandataire, sans quoi le port reste ouvert au réseau. 29 décembre 2026 (#31) : le cache rendu après 5 min sans requête, pour qu'un agent qui mesure la mémoire au repos sache ce qu'il voit. 28 décembre 2026 (retours de Notes v0.2) : `[server] max_view_rows`, la borne d'une liste entière, que l'agent croyait fixe à 1 000. 21 décembre 2026 (contre-essai de #2) : `LINGOT_CACHE_MB` faux refusé au démarrage et défaut calé sur la mémoire du conteneur, que l'agent qui déploie doit connaître. 15 décembre 2026 : `--port` et `import_password_cost`, que l'agent de Réservations a contournés par une copie de l'application et 146 s d'import. banc n° 4 : la précision après le code de `X-Lingot-Error` et le jeton `_csrf` d'une page sans formulaire, deux défauts du script de vérification de l'agent. le format CSV par type, `lingot try` et l'état `pending` : banc n° 2 ; les bornes de l'essai (boucle locale, jamais de tunnel) : rapport n° 62",
    ),
    (
        "lingot://recettes/direct",
        3_000,
        "le bouton d'action dans une zone, avec son exemple : banc n° 2",
    ),
    (
        "lingot://recettes/formulaire-direct",
        2_300,
        "ce qu'une zone `lingot-live` admet d'un `ui=\"form\"`",
    ),
    (
        "lingot://recettes/interface-riche",
        2_350,
        "31 décembre 2026 (#46) : pourquoi les onglets, menus et infobulles n'ont pas les rôles APG, et la voie quand un cahier les exige",
    ),
    (
        "lingot://recettes/interface",
        2_600,
        "31 décembre 2026 (#46) : clair ou sombre au choix du visiteur ; les classes de l'application ; feuille liée, règle non vide, poids compté : rapport n° 62",
    ),
    (
        "lingot://recettes/formulaires",
        2_200,
        "les champs d'un gabarit inclus et `form=` : rapport n° 62",
    ),
    (
        "lingot://recettes/roles",
        6_000,
        "banc n° 4 : inviter dans une équipe, la place étant la ligne de membre sans compte ; l'agent avait écrit une table d'invitations recopiée et reçu sept erreurs. une application à trois rôles de bout en bout (schéma, prédicats, vues, actions) et l'invitation d'un tiers par jeton prouvé (13 décembre 2026, sans `unscoped`) : banc n° 3, où l'agent a dû l'assembler depuis quatre recettes. Rapport n° 66 : le jeton n'est rendu que pour un dossier sans client et expire, et la phrase « un rôle global ne cloisonne pas ses porteurs » ; sans elles la recette enseignait un jeton éternel et un filet absent",
    ),
    (
        "lingot://recettes/code",
        3_000,
        "la table, les deux actions et la forme qui compte un échec sans `check` : banc n° 3. Rapport n° 66 : le plafond par compte et par fenêtre (un code vivant, délai avant le suivant, compteur gardé) et pourquoi `unique (owner)` et `set null` ; la version courte laissait deviner un code en 98 secondes",
    ),
    (
        "lingot://erreurs/E0305",
        2_300,
        "banc n° 4 : la ligne trouvée par jeton puis recopiée (une seule erreur) et le rôle écrit sous un rôle global prouvé ; rapport n° 69 : la valeur recopiée d'une ligne que la règle prouve, sans quoi la fiche laisse croire qu'approuver par un `id` demande `unscoped` ; la déclaration `unguarded` d'une vue, refusée ailleurs : rapport n° 62 ; le rôle global prouvé et l'erreur unique par cause : banc n° 3 ; le jeton prouvé, forme (T) : 13 décembre 2026, sans cette phrase la fiche enseigne encore `unscoped` pour une invitation ; la clé étrangère libre : rapport n° 68",
    ),
    (
        "lingot://erreurs/E0404",
        1_450,
        "rapport n° 70 : chaque table d'un `array` liée à la ligne extérieure, suite comprise (sans elle, la vue lisait la table pour tous). Le total par valeur d'un `generate_series` : la jointure groupée, que l'agent du banc n° 3 a dû trouver seul",
    ),
    (
        "lingot://erreurs/E0307",
        1_100,
        "rapport n° 70 : où s'écrit la limite (avant `unscoped`, jamais sur une page ni un `download`)",
    ),
    (
        "lingot://erreurs/E0549",
        1_200,
        "rapport n° 70 : les éléments de phrase et les conteneurs inertes où un graphique est refusé",
    ),
    (
        "lingot://erreurs/E0217",
        1_100,
        "`random_code(n)` et sa longueur littérale, à côté de `random_token()` : banc n° 3",
    ),
    (
        "lingot://recettes/upsert",
        2_100,
        "ce que compte `let n = insert ... do update` : rapport n° 62",
    ),
    (
        "lingot://ui/composants/form",
        1_200,
        "ce qu'une zone `lingot-live` admet du composant",
    ),
    (
        "lingot://erreurs/E0216",
        1_200,
        "`let n = insert` (lignes comptées) s'ajoute aux formes de `let`",
    ),
    (
        "lingot://erreurs/E0501",
        1_200,
        "l'attribut booléen conditionnel, seule interpolation admise dans une balise",
    ),
    (
        "lingot://erreurs/E0517",
        1_200,
        "le `ui=\"form\"` sans champ à saisir, admis dans une zone `lingot-live`",
    ),
    (
        "lingot://erreurs/E0518",
        1_200,
        "la case écrite deux fois dans un `<label>` et les textes d'un formulaire à saisie",
    ),
    (
        "lingot://erreurs/E0506",
        1_200,
        "`{{> content}}` dans un formulaire d'action : rapport n° 62",
    ),
    (
        "lingot://erreurs/E0507",
        1_200,
        "l'attribut `form` d'un champ : rapport n° 62",
    ),
    (
        "lingot://erreurs/E0519",
        1_200,
        "ce qui déclare une classe de l'application, et la feuille liée : rapport n° 62",
    ),
    (
        "lingot://erreurs/E0130",
        1_400,
        "nomme chaque clé de lingot.toml et ses bornes",
    ),
    (
        "lingot://recettes/extensions",
        3_100,
        "les bornes déclarées `[extensions]` et le type `file` : tranche du 11 décembre 2026 ; les deux comptes du débit et la borne nommée de `too_costly` : rapport n° 63 ; la file pleine (`extension_queue_full`) et ses deux réglages : issue #25",
    ),
    (
        "lingot://recettes/extensions-kit",
        3_300,
        "un module entier (calcul, fichier lu, fichier produit), la table des types et les aides du kit ; le module écrit les trois fonctions de `extensions-fichiers`, `build.rs` et les 32 niveaux sont dits : rapport n° 63",
    ),
    (
        "lingot://recettes/extensions-fichiers",
        3_500,
        "l'import d'un fichier et l'export d'une vue, de la table à la route, avec leurs bornes ; ce que `through` juge avant de lire, `503 busy`, `HEAD` et `Range` : rapport n° 63 ; le type servi déclaré (`type \"text/csv\"`) : issue #7",
    ),
    (
        "lingot://recettes/stockage",
        2_200,
        "le fichier en cours de rangement compte dans les quotas, et `lingot storage` compte les objets sans ligne : rapport n° 63",
    ),
    (
        "lingot://recettes/partage",
        3_100,
        "rapport n° 69 : la demande d'accès approuvée par son `id`, avec la règle qui prouve la ligne lue ; sans ce cas un agent recevait E0305 et une correction qui vidait l'action de son sens",
    ),
    (
        "lingot://recettes/extensions-module",
        2_400,
        "la convention nue reste documentée à côté du kit, `file` compris",
    ),
    (
        "lingot://recettes/extensions-vues",
        3_700,
        "26 décembre 2026 : l'appel dans un `check` de vue (l'agent neuf de Notes v0.2 ne trouvait aucune place pour juger un paramètre) ; rapport n° 69 : derrière un proxy déclaré, le port ne s'atteint que par lui, et qui épuise le compte d'une adresse le ferme à ses voisins ; l'appel par ligne (13 décembre 2026) : place, arguments, pureté, coût, borne, débit et chemins de lecture tiennent dans une seule lecture ; rapport n° 68 : la part des fils, le compte par adresse, la mise en page qui ferme toute l'interface à l'appelant épuisé et le libellé d'un `reference`, quatre pièges qu'un agent ne devine pas",
    ),
    (
        "lingot://ref/acces",
        7_500,
        "28 décembre 2026 (retours de Notes v0.2) : les deux gardes que la note des vues sans prédicat reconnaît désormais, sans quoi un agent récrit une jointure d'appartenance juste en appel de prédicat ou la tait par `unguarded` ; issue #40 (26 décembre 2026) : 404 au non-membre et 403 au membre sans le rôle dans une même règle, la forme qu'un agent essaie d'abord ; rapport n° 70 : la lecture par une valeur (`by value`), que `lingot access` écrit ; rapport n° 69 : la valeur recopiée d'une ligne que la règle prouve, quatrième forme admise ; rapport n° 68 : la clé étrangère libre et la forme admise ; sans elle un agent corrige E0305 en ajoutant `unscoped`, ce qui est la faille",
    ),
    (
        "lingot://recettes/decimaux",
        2_200,
        "29 décembre 2026 (#37) : le décimal sort en nombre JSON, et la voie d'une chaîne (`|| ''`) quand un client JavaScript lirait plus de 15 chiffres",
    ),
    (
        "lingot://recettes/markdown",
        2_300,
        "30 décembre 2026 (site zockerfux) : `{{markdown x editorial}}`, liens suivis, images de même origine et tableaux du texte d'une rédaction",
    ),
    (
        "lingot://recettes/collections",
        2_100,
        "29 décembre 2026 (retours d'Atlas v0.3) : l'ordre de l'`array` choisi par `?sort=`, sans quoi un agent tient une table des positions de chaque ligne dans chaque tri",
    ),
    (
        "lingot://erreurs/E0410",
        1_100,
        "29 décembre 2026 (retours d'Atlas v0.3) : une vue `returns one` trie son seul `array(...)` ; l'ancien refus disait l'inverse",
    ),
    (
        "lingot://erreurs/E0607",
        1_200,
        "30 décembre 2026 (#43) : `when (...)` sur `load` et `expose`, ses formes et l'exception de la vue `public` ; la fiche ne le disait pas",
    ),
    (
        "lingot://erreurs/E0409",
        1_100,
        "28 décembre 2026 (retours de Notes v0.2) : la troisième voie, la ligne que la règle prouve, sans quoi un agent relit la ligne par un `let` ou dénormalise",
    ),
    (
        "lingot://erreurs/E0553",
        1_400,
        "les deux règles du type `file` s'ajoutent à la place de l'appel ; la seconde place, colonne d'une vue : 13 décembre 2026",
    ),
    (
        "lingot://erreurs/E0605",
        1_400,
        "la forme `through` s'ajoute à `as csv`",
    ),
];

/// Plafond d'une ressource, en octets : le sien s'il est déclaré dans
/// [`CAPS`], sinon celui de sa famille.
pub fn cap(uri: &str) -> usize {
    if let Some(c) = CAPS.iter().find(|c| c.0 == uri) {
        return c.1;
    }
    if uri.starts_with("lingot://ref/") {
        CAP_REF
    } else if uri.starts_with("lingot://recettes/") {
        CAP_RECIPE
    } else {
        CAP_SHEET
    }
}

/// Ce qu'un agent lit forcément avant d'écrire : après la liste des
/// ressources, le cœur. Le reste se lit à la demande, depuis l'index.
pub const STARTUP: &[&str] = &["lingot://spec"];

/// Budget du chemin de démarrage, en octets : la liste des ressources (URI
/// et description de chacune, gabarits d'URI compris) et les ressources de
/// [`STARTUP`].
pub const STARTUP_BUDGET: usize = 22_000;

/// Gabarits d'URI : (gabarit, nom, description).
pub const TEMPLATES: &[(&str, &str, &str)] = &[
    (
        "lingot://erreurs/{code}",
        "Fiche d'erreur",
        "Cause, exemple fautif et exemple corrigé d'un code d'erreur du compilateur (E0101 à E0803)",
    ),
    (
        "lingot://ui/composants/{nom}",
        "Fiche de composant",
        "Élément, options, obligatoire, règles et exemple d'un composant ui=\"...\" (noms : lingot://ui)",
    ),
];

/// Octets du chemin de démarrage (voir [`STARTUP_BUDGET`]).
pub fn startup_bytes() -> usize {
    let listed: usize = fixed().iter().map(|r| r.uri.len() + r.description.len()).sum();
    let templates: usize = TEMPLATES.iter().map(|t| t.0.len() + t.2.len()).sum();
    let read: usize = STARTUP.iter().filter_map(|u| read(u)).map(|t| t.len()).sum();
    listed + templates + read
}

const RECIPES: &[(&str, &str, &str)] = &[
    (
        "exploitation",
        "Servir, importer des CSV, essayer par HTTP",
        include_str!("../resources/recettes/exploitation.md"),
    ),
    (
        "essais",
        "Essais déclarés en Lingot et lingot test : as, do, see, get, expect, seed",
        include_str!("../resources/recettes/essais.md"),
    ),
    (
        "deploiement",
        "Déployer en conteneur : Dockerfile, lingot check à la construction, migration, /_lingot/health, sauvegarde à chaud",
        include_str!("../resources/recettes/deploiement.md"),
    ),
    (
        "production",
        "Mettre en production : derrière Caddy, TLS natif, mise à jour sans coupure (SIGUSR2), unité systemd",
        include_str!("../resources/recettes/production.md"),
    ),
    (
        "supervision",
        "Superviser la production : lingot monitor, lingot logs, /_lingot/monitor, alertes",
        include_str!("../resources/recettes/supervision.md"),
    ),
    (
        "interface",
        "Interface : [ui], composants ui=\"button\", classes Tailwind 4, libellés et erreurs de champ, budgets",
        include_str!("../resources/recettes/interface.md"),
    ),
    (
        "interface-riche",
        "Interface sans JavaScript : dialogue, tiroir, menu, popover, onglets, accordéon, infobulle, notification ; liste filtrée",
        include_str!("../resources/recettes/interface-riche.md"),
    ),
    (
        "formulaire-direct",
        "Formulaire sans rechargement ui=\"form\", validation à la sortie d'un champ, sauvegarde automatique avec version et conflit 409",
        include_str!("../resources/recettes/formulaire-direct.md"),
    ),
    (
        "tableau-editable",
        "Tableau éditable comme un tableur, ui=\"datatable editable\" : une cellule, un formulaire ui=\"form\", clavier, version par ligne",
        include_str!("../resources/recettes/tableau-editable.md"),
    ),
    (
        "markdown",
        "Texte mis en forme : Markdown restreint stocké en text, rendu échappé {{markdown x}}, champ ui=\"textarea markdown\" avec barre d'outils et aperçu",
        include_str!("../resources/recettes/markdown.md"),
    ),
    (
        "selecteurs",
        "Choix multiple ui=\"multiselect\" vers un paramètre json, référence par recherche ui=\"reference <vue>\" vers un id, sans charger toute la table",
        include_str!("../resources/recettes/selecteurs.md"),
    ),
    (
        "ecran-crud",
        "Écran CRUD soigné, de bout en bout : formulaire et son erreur, notification, tableau trié et paginé, état vide, dialogue de confirmation",
        include_str!("../resources/recettes/ecran-crud.md"),
    ),
    (
        "tableau",
        "Tableau de données : tri déclaré sort (...), pagination, fil d'Ariane, étapes, progression, sélecteur de date",
        include_str!("../resources/recettes/tableau.md"),
    ),
    (
        "icones",
        "Icônes : <svg ui=\"icon nom\">, options, accessibilité, noms de a à d",
        include_str!("../resources/recettes/icones.md"),
    ),
    (
        "icones-suite",
        "Icônes : noms de e à w",
        include_str!("../resources/recettes/icones-suite.md"),
    ),
    (
        "traductions",
        "Plusieurs langues : catalogues messages/<code>.toml, {{t 'clé'}}, pluriels, dates et nombres, choix de la langue",
        include_str!("../resources/recettes/traductions.md"),
    ),
    (
        "site",
        "Site public : langue dans le chemin (/en/...), hreflang, pages cache, fichiers public/ à la racine, sitemap",
        include_str!("../resources/recettes/site.md"),
    ),
    (
        "migrations",
        "Changer le schéma d'une base remplie : lingot migrate, déclarations migrate",
        include_str!("../resources/recettes/migrations.md"),
    ),
    (
        "effets",
        "Appeler un service extérieur (e-mail, API) : effect, perform, reprises, secrets",
        include_str!("../resources/recettes/effets.md"),
    ),
    (
        "decimaux",
        "Prix, taux, mesures : le type exact decimal(s), round, division",
        include_str!("../resources/recettes/decimaux.md"),
    ),
    (
        "json",
        "Documents JSON : type json, lecture d'un champ, réponse JSON d'un service extérieur",
        include_str!("../resources/recettes/json.md"),
    ),
    (
        "flux",
        "Ingérer un flux partenaire : une ligne par élément d'un tableau JSON (json_each)",
        include_str!("../resources/recettes/flux.md"),
    ),
    (
        "upsert",
        "Mettre à jour la ligne déjà présente sous la même clé unique : on conflict (k) do update",
        include_str!("../resources/recettes/upsert.md"),
    ),
    (
        "lots",
        "Écrire ou supprimer des milliers de lignes sans retenir les autres écritures : in batches",
        include_str!("../resources/recettes/lots.md"),
    ),
    (
        "pagination",
        "Vue paginée, lien « page suivante », filtres conservés",
        include_str!("../resources/recettes/pagination.md"),
    ),
    (
        "partage",
        "Table de membres, prédicats de lecture et d'écriture, règles",
        include_str!("../resources/recettes/partage.md"),
    ),
    (
        "roles",
        "Application à rôles (administrateur, personnel, client) : rôle global prouvé sans unscoped, invitation d'un tiers par jeton",
        include_str!("../resources/recettes/roles.md"),
    ),
    (
        "code",
        "Code à usage unique : random_code(n), essais comptés sans check, expiration",
        include_str!("../resources/recettes/code.md"),
    ),
    (
        "debit",
        "Débit déclaré dans la règle : limit n [failures] per interval, par adresse ou par compte, 429 et Retry-After",
        include_str!("../resources/recettes/debit.md"),
    ),
    (
        "agregats",
        "Compteurs par groupe avec count(...) filter et left join",
        include_str!("../resources/recettes/agregats.md"),
    ),
    (
        "collections",
        "array(select ...) pour des lignes imbriquées",
        include_str!("../resources/recettes/collections.md"),
    ),
    (
        "formulaires",
        "Action, formulaire, erreur affichée, résultat lu une fois",
        include_str!("../resources/recettes/formulaires.md"),
    ),
    (
        "api",
        "expose, jeton, formes de réponses et d'erreurs",
        include_str!("../resources/recettes/api.md"),
    ),
    (
        "auth",
        "Pages d'inscription et de connexion avec les actions intégrées",
        include_str!("../resources/recettes/auth.md"),
    ),
    (
        "oidc",
        "Connexion par un fournisseur d'identité (OIDC) : [oidc.<nom>] dans lingot.toml, lien /_lingot/oidc/<nom>/start",
        include_str!("../resources/recettes/oidc.md"),
    ),
    (
        "visiteur",
        "Lignes attachées à un navigateur sans compte (panier, propositions) : session.visitor, colonne default session.visitor, règle jugée pour tout visiteur",
        include_str!("../resources/recettes/visiteur.md"),
    ),
    (
        "comptes",
        "Inscription avec profil, connexion avec redirection selon le rôle (auth_signup, auth_login dans une action)",
        include_str!("../resources/recettes/comptes.md"),
    ),
    (
        "mot-de-passe",
        "Mot de passe oublié ou changé : random_token(), auth_set_password",
        include_str!("../resources/recettes/mot-de-passe.md"),
    ),
    (
        "operateur",
        "Règle operator, en-tête secret, parcours complets, horloge figée, planification",
        include_str!("../resources/recettes/operateur.md"),
    ),
    (
        "fichiers",
        "Fichier téléversé : type file, formulaire, liste, download",
        include_str!("../resources/recettes/fichiers.md"),
    ),
    (
        "images",
        "Image envoyée affichée dans une page : download ... as image, <img src>, cache",
        include_str!("../resources/recettes/images.md"),
    ),
    (
        "stockage",
        "Stockage des fichiers : magasin d'objets local ou S3, quotas, ramasse-miettes, sauvegarde, migration",
        include_str!("../resources/recettes/stockage.md"),
    ),
    (
        "exports",
        "Export CSV d'une vue de liste (download ... as csv), document imprimable (feuille @media print)",
        include_str!("../resources/recettes/exports.md"),
    ),
    (
        "listes",
        "Catalogue et liste d'administration avec scan (...), recherche contains, total par jour",
        include_str!("../resources/recettes/listes.md"),
    ),
    (
        "creneaux",
        "Créneaux libres d'une journée : generate_series (vue ou array) et not exists borné",
        include_str!("../resources/recettes/creneaux.md"),
    ),
    (
        "api-contrat",
        "Contrat JSON : objets imbriqués (as objet.clé), réponse d'une action par une vue (returns), codes d'erreur renommés ([api.errors])",
        include_str!("../resources/recettes/api-contrat.md"),
    ),
    (
        "gabarit-commun",
        "Utilisateur courant et menu dans le gabarit commun : layout ... load",
        include_str!("../resources/recettes/gabarit-commun.md"),
    ),
    (
        "direct",
        "Page mise à jour en direct, sans rechargement : attribut lingot-live",
        include_str!("../resources/recettes/direct.md"),
    ),
    (
        "verifications",
        "Refuser un paramètre dans une vue : check ... else 'code' [status n] avant le select",
        include_str!("../resources/recettes/verifications.md"),
    ),
    (
        "historique",
        "Historique d'une ligne avec ses auteurs : table ... with history, vue sur history(t)",
        include_str!("../resources/recettes/historique.md"),
    ),
    (
        "recherche",
        "Recherche plein texte : matches(x.col, ..., :q), order by rank desc ou id desc, bornée par la règle",
        include_str!("../resources/recettes/recherche.md"),
    ),
    (
        "geo",
        "Recherche géographique : within(x.lat, x.lon, :lat, :lon, :km) par distance, inside(...) pour un rectangle de carte",
        include_str!("../resources/recettes/geo.md"),
    ),
    (
        "modules-client",
        "JavaScript de l'application : client/<nom>.js et l'hôte lingot-module, données d'un load en JSON, lingot.read, lingot.act, [client] hosts",
        include_str!("../resources/recettes/modules-client.md"),
    ),
    (
        "carte",
        "Carte ui=\"map\" (Leaflet embarqué) : [map] tiles et attribution, lieux <a data-lat data-lon>, search relié à inside(...)",
        include_str!("../resources/recettes/carte.md"),
    ),
    (
        "extensions",
        "Code métier en Rust : extern function ... from \"m.wasm\", appel let v = f(args) dans une action, bornes et [extensions], où l'appel s'exécute",
        include_str!("../resources/recettes/extensions.md"),
    ),
    (
        "extensions-kit",
        "Écrire un module d'extension : lingot ext new, lingot ext build, fonctions Rust ordinaires et export!, aides json et csv",
        include_str!("../resources/recettes/extensions-kit.md"),
    ),
    (
        "extensions-fichiers",
        "Fichier passé à un module, fichier produit rangé dans une colonne file, export d'une vue par download ... through",
        include_str!("../resources/recettes/extensions-fichiers.md"),
    ),
    (
        "extensions-vues",
        "Fonction d'extension appelée par ligne dans une vue : select f(x.col, :p) as v, place admise, coût par ligne rendue, view_fuel",
        include_str!("../resources/recettes/extensions-vues.md"),
    ),
    (
        "extensions-module",
        "Module d'extension sans le kit ou dans un autre langage : convention d'appel nue, colle text/json/file, wasm32-unknown-unknown",
        include_str!("../resources/recettes/extensions-module.md"),
    ),
    (
        "gabarits",
        "Gabarits : partiel qui reçoit une ligne, date en toutes lettres, liens #mot et @nom, comparaisons < >, onglet courant",
        include_str!("../resources/recettes/gabarits.md"),
    ),
    (
        "fonctions",
        "Fonctions intégrées et type rendu (only rend un bool), noms réservés, fichier présent ou facultatif",
        include_str!("../resources/recettes/fonctions.md"),
    ),
    (
        "mentions",
        "Notifier les comptes nommés par leur nom ou identifiant dans un tableau JSON (json_each, unscoped)",
        include_str!("../resources/recettes/mentions.md"),
    ),
    (
        "fil",
        "Fil d'actualité paginé : page fusionnée (messages de ceux que je suis, sans écriture à la publication), refiltre ; colonnes reprises (columns)",
        include_str!("../resources/recettes/fil.md"),
    ),
];

macro_rules! example_files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../examples/notes/app/", $path)))),*]
    };
}

/// Fichiers de l'application d'exemple, dans l'ordre de lecture conseillé.
pub const EXAMPLE: &[(&str, &str)] = example_files![
    "lingot.toml",
    "schema.lingot",
    "policies.lingot",
    "views.lingot",
    "actions.lingot",
    "pages.lingot",
    "templates/base.html",
    "templates/signup.html",
    "templates/login.html",
    "templates/home.html",
    "templates/notebook.html",
    "templates/note.html",
    "templates/members.html",
    "templates/reminders.html",
    "templates/settings.html",
    "static/app.css",
];

/// L'application d'exemple, tous fichiers concaténés avec leur chemin.
pub fn example() -> String {
    example_in(Lang::Fr)
}

/// L'application d'exemple, son en-tête dans la langue demandée.
/// Les commentaires de `examples/notes/`, en anglais (#16) : le reste de
/// l'exemple est déjà en anglais. `tests/english.rs` vérifie qu'aucun
/// commentaire ne reste en français.
pub const EXAMPLE_COMMENTS_EN: &[(&str, &str)] = &[
    (
        "-- Sans `load`, une page est publique : `authenticated` la réserve.",
        "-- Without `load`, a page is public: `authenticated` reserves it.",
    ),
    (
        "-- API JSON, par jeton `Authorization: Bearer`.",
        "-- JSON API, by `Authorization: Bearer` token.",
    ),
    (
        "-- Crée le mot-clé dans le carnet de la note s'il manque, puis l'attache.",
        "-- Creates the keyword in the note's notebook if it is missing, then attaches it.",
    ),
    (
        "-- L'accès passe toujours par `members`, propriétaire compris.",
        "-- Access always goes through `members`, owner included.",
    ),
    (
        "-- Accueil : les carnets de l'utilisateur et leurs compteurs.",
        "-- Home: the user's notebooks and their counters.",
    ),
    (
        "-- Un carnet et le rôle de l'utilisateur courant. Zéro ligne : 404.",
        "-- A notebook and the current user's role. Zero rows: 404.",
    ),
    (
        "-- Notes d'un carnet : filtres optionnels, mots-clés imbriqués, pages de 20.",
        "-- Notes of a notebook: optional filters, nested keywords, pages of 20.",
    ),
    (
        "-- Rappels à venir, tous carnets accessibles confondus.",
        "-- Upcoming reminders, across every accessible notebook.",
    ),
];

pub fn example_in(lang: Lang) -> String {
    let mut out = String::from(match lang {
        Lang::Fr => {
            "# Application d'exemple : carnets de notes partagés\n\nUne application Lingot complète. Chaque fichier est précédé de son chemin.\n"
        }
        Lang::En => {
            "# Example application: shared notebooks\n\nA complete Lingot application. Each file is preceded by its path.\n"
        }
    });
    for (path, text) in EXAMPLE {
        out.push_str("\n=== app/");
        out.push_str(path);
        out.push('\n');
        let mut text = text.trim_end().to_string();
        if lang == Lang::En {
            for (fr, en) in EXAMPLE_COMMENTS_EN {
                text = text.replace(fr, en);
            }
        }
        out.push_str(&text);
        out.push('\n');
    }
    out
}

/// Une fiche d'erreur, telle qu'écrite dans `erreurs.txt`.
pub struct Sheet {
    pub code: &'static str,
    pub title: &'static str,
    pub cause: String,
    /// (`lingot`, `home`, `toml` ou `none`, texte)
    pub bad: (&'static str, String),
    pub good: (&'static str, String),
}

pub fn sheets() -> Vec<Sheet> {
    sheets_in(Lang::Fr)
}

/// Les fiches d'erreur dans la langue demandée (le français s'il n'y a pas
/// de traduction).
pub fn sheets_in(lang: Lang) -> Vec<Sheet> {
    let text = match (lang, ERRORS_EN) {
        (Lang::En, Some(en)) => en,
        _ => ERRORS,
    };
    let mut out = Vec::new();
    for block in text.split("\n# ").map(|b| b.trim_start_matches("# ")) {
        let Some((head, rest)) = block.split_once('\n') else {
            continue;
        };
        let Some((code, title)) = head.split_once(' ') else {
            continue;
        };
        let Some((cause, rest)) = rest.split_once("--- bad ") else {
            continue;
        };
        let Some((bad, good)) = rest.split_once("--- good ") else {
            continue;
        };
        let part = |s: &'static str| -> (&'static str, String) {
            let (kind, text) = s.split_once('\n').unwrap_or((s, ""));
            (kind.trim(), text.trim().to_string())
        };
        out.push(Sheet {
            code,
            title,
            cause: cause.trim().to_string(),
            bad: part(bad),
            good: part(good),
        });
    }
    out
}

const CONTEXT_EN: &str = "Context of the examples: a table `notes (id, owner, title, color, pinned, due)`, a view `my_notes()`, an action `add_note(title)` and a page `/` that loads `notes = my_notes()`.";

const CONTEXT: &str = "Contexte des exemples : une table `notes (id, owner, title, color, pinned, due)`, une vue `my_notes()`, une action `add_note(title)` et une page `/` qui charge `notes = my_notes()`.";

fn fence(kind: &str) -> &'static str {
    match kind {
        "lingot" => "sql",
        "home" => "html",
        _ => "toml",
    }
}

/// Texte d'une fiche : cause, exemple fautif, exemple corrigé.
pub fn sheet_text(s: &Sheet) -> String {
    sheet_text_in(Lang::Fr, s)
}

/// Texte d'une fiche, ses intitulés dans la langue demandée.
pub fn sheet_text_in(lang: Lang, s: &Sheet) -> String {
    let (sep, bad, good, drop, context) = match lang {
        Lang::Fr => (
            " : ",
            "Fautif :",
            "Corrigé :",
            "Corrigé : supprime cette déclaration.",
            CONTEXT,
        ),
        Lang::En => (": ", "Wrong:", "Fixed:", "Fixed: remove this declaration.", CONTEXT_EN),
    };
    let mut out = format!("# {}{sep}{}\n\n{}\n", s.code, s.title, s.cause);
    if s.bad.0 != "none" {
        out.push_str(&format!("\n{bad}\n```{}\n{}\n```\n", fence(s.bad.0), s.bad.1));
        if s.good.1.is_empty() {
            out.push_str(&format!("\n{drop}\n"));
        } else {
            out.push_str(&format!("\n{good}\n```{}\n{}\n```\n", fence(s.good.0), s.good.1));
        }
        out.push('\n');
        out.push_str(context);
        out.push('\n');
    }
    out
}

/// Ressources fixes (les fiches d'erreur passent par un gabarit d'URI).
pub fn fixed() -> Vec<Resource> {
    fixed_fr()
}

/// Ressources fixes dans la langue demandée : chacune en anglais si sa
/// traduction existe, en français sinon.
pub fn fixed_in(lang: Lang) -> Vec<Resource> {
    let mut out = fixed_fr();
    if lang == Lang::Fr {
        return out;
    }
    for r in &mut out {
        if r.uri == "lingot://spec" {
            r.name = "Lingot v0: the core";
            r.description = "The core, to read first: project, types, one declaration of each kind, templates, forms, tools, and the index that names the resource to read for each topic.";
            r.text = SPEC_EN.to_string();
        } else if r.uri == "lingot://exemples/notes" {
            r.name = "Example application";
            r.description = "A complete application (shared notebooks), every file with its path. Read it before your first application.";
            r.text = example_in(Lang::En);
        } else if r.uri == "lingot://ui" {
            r.name = "Interface components";
            r.description = "Catalogue of the ui=\"...\" components: [ui], themes, palettes, one line per component (elements, options), common rules. A component's sheet: lingot://ui/composants/<name> or the ui_component tool.";
            r.text = crate::ui::index_in(Lang::En);
        } else if r.uri == "lingot://ui/classes" {
            r.name = "Tailwind classes";
            r.description =
                "The subset of Tailwind 4 utilities in families and ranges; one precise class: the ui_class tool.";
            r.text = crate::ui::classes_in(Lang::En);
        } else if let Some(slug) = r.uri.strip_prefix("lingot://ref/") {
            if let Some(t) = english(REFS_EN, slug) {
                r.name = "Reference";
                r.description = t.1;
                r.text = t.2.to_string();
            }
        } else if let Some(slug) = r.uri.strip_prefix("lingot://recettes/")
            && let Some(t) = english(RECIPES_EN, slug)
        {
            r.name = "Recipe";
            r.description = t.1;
            r.text = t.2.to_string();
        }
    }
    out
}

/// Gabarits d'URI dans la langue demandée.
pub fn templates_in(lang: Lang) -> Vec<(&'static str, &'static str, &'static str)> {
    match lang {
        Lang::Fr => TEMPLATES.to_vec(),
        Lang::En => vec![
            (
                TEMPLATES[0].0,
                "Error sheet",
                "Cause, wrong example and fixed example of a compiler error code (E0101 to E0803)",
            ),
            (
                TEMPLATES[1].0,
                "Component sheet",
                "Element, options, requirements, rules and example of a ui=\"...\" component (names: lingot://ui)",
            ),
        ],
    }
}

fn fixed_fr() -> Vec<Resource> {
    let mut out = vec![
        Resource {
            uri: "lingot://spec".into(),
            name: "Lingot v0 : le cœur",
            description: "Le cœur, à lire en premier : projet, types, une déclaration de chaque sorte, gabarits, formulaires, outils, et l'index qui dit quelle ressource lire pour chaque sujet.",
            text: SPEC.to_string(),
        },
        Resource {
            uri: "lingot://exemples/notes".into(),
            name: "Application d'exemple",
            description: "Une application complète (carnets de notes partagés), tous fichiers avec leur chemin. À lire avant ta première application.",
            text: example(),
        },
    ];
    out.push(Resource {
        uri: "lingot://ui".into(),
        name: "Composants d'interface",
        description: "Catalogue des composants ui=\"...\" : [ui], thèmes, palettes, une ligne par composant (éléments, options), règles communes. Fiche d'un composant : lingot://ui/composants/<nom> ou l'outil ui_component.",
        text: crate::ui::index(),
    });
    out.push(Resource {
        uri: "lingot://ui/classes".into(),
        name: "Classes Tailwind",
        description: "Le sous-ensemble des utilitaires Tailwind 4 en familles et plages ; une classe précise : outil ui_class.",
        text: crate::ui::classes(),
    });
    for (slug, description, text) in REFS {
        out.push(Resource {
            uri: format!("lingot://ref/{slug}"),
            name: "Référence",
            description,
            text: text.to_string(),
        });
    }
    for (slug, description, text) in RECIPES {
        out.push(Resource {
            uri: format!("lingot://recettes/{slug}"),
            name: "Recette",
            description,
            text: text.to_string(),
        });
    }
    out
}

/// Contenu d'une ressource, fiches d'erreur comprises.
pub fn read(uri: &str) -> Option<String> {
    read_in(Lang::Fr, uri)
}

/// Contenu d'une ressource dans la langue demandée (en français si elle n'a
/// pas de traduction).
pub fn read_in(lang: Lang, uri: &str) -> Option<String> {
    if lang == Lang::En {
        if let Some(code) = uri.strip_prefix("lingot://erreurs/") {
            let code = code.to_ascii_uppercase();
            return sheets_in(lang)
                .iter()
                .find(|s| s.code == code)
                .map(|s| sheet_text_in(lang, s));
        }
        if let Some(slug) = uri.strip_prefix("lingot://recettes/")
            && let Some(t) = english(RECIPES_EN, &slug.to_ascii_lowercase())
        {
            return Some(t.2.to_string());
        }
        if let Some(slug) = uri.strip_prefix("lingot://ref/")
            && let Some(t) = english(REFS_EN, &slug.to_ascii_lowercase())
        {
            return Some(t.2.to_string());
        }
        if uri == "lingot://spec"
            || uri == "lingot://exemples/notes"
            || uri == "lingot://ui"
            || uri == "lingot://ui/classes"
        {
            return fixed_in(lang).into_iter().find(|r| r.uri == uri).map(|r| r.text);
        }
    }
    if uri.starts_with(crate::ui::SHEET_PREFIX) {
        return crate::ui::read_in(lang, uri);
    }
    if let Some(code) = uri.strip_prefix("lingot://erreurs/") {
        let code = code.to_ascii_uppercase();
        return sheets().iter().find(|s| s.code == code).map(sheet_text);
    }
    // Rapport n° 50, B9 : le nom d'une recette, comme celui d'une fiche, se
    // lit sans tenir compte de la casse.
    if let Some(slug) = uri.strip_prefix("lingot://recettes/") {
        let slug = slug.to_ascii_lowercase();
        return RECIPES.iter().find(|r| r.0 == slug).map(|r| r.2.to_string());
    }
    if let Some(slug) = uri.strip_prefix("lingot://ref/") {
        let slug = slug.to_ascii_lowercase();
        return REFS.iter().find(|r| r.0 == slug).map(|r| r.2.to_string());
    }
    fixed().into_iter().find(|r| r.uri == uri).map(|r| r.text)
}

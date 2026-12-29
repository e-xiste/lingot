//! Catalogue des composants d'interface pour les agents (9 décembre 2026).
//!
//! Tout ce qui se calcule vient du code : composants, éléments, `type`,
//! options, attributs posés, argument (`lingot_ui::components`), modules et
//! poids (`lingot_ui::scripts`), clés et défauts de `[ui]`
//! (`lingot_check::ir::UiConfig`), thèmes et palettes (`lingot_ui::theme`),
//! utilitaires Tailwind (`lingot_ui::utilities::families`). Les règles, ce
//! qui est obligatoire et l'exemple de chaque fiche viennent de
//! `lingot_ui::guide`, vérifiés par les tests de ce crate.

use crate::resources::Lang;
use lingot_syntax::diag::json_str;
use lingot_ui::components::{self, COMPONENTS, Component};
use lingot_ui::{guide, scripts, theme, utilities};

/// Préfixe des fiches de composants.
pub const SHEET_PREFIX: &str = "lingot://ui/composants/";

/// Application où chaque exemple de fiche compile (décrite dans l'index) :
/// `lingot.toml`, source, gabarit commun, page de connexion, fichier
/// statique. L'exemple est le gabarit `home.html` de la page `/`.
pub mod context {
    pub const TOML: &str = "name = \"notes\"\n[server]\nport = 8101\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/notes.redb\"\n[ui]\nmax_js_bytes = 170000\nmax_js_gzip_bytes = 52000\n[map]\ntiles = \"https://tiles.example.org/{z}/{x}/{y}.png\"\nattribution = \"© OpenStreetMap contributors\"\n";
    pub const SOURCE: &str = "enum color ('gray', 'red', 'blue');
table notes (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null,
  body text not null default '',
  color color not null default 'gray',
  pinned bool not null default false,
  due date,
  scan file
);
view notes_list(q text = null) as
  select n.id, n.title, n.color, n.due from notes n
  where n.owner = session.user_id and (:q is null or contains(lower(n.title), lower(:q)))
  order by n.title, n.id
  page 20 sort (title, due);
policy notes_list: authenticated;
view notes_by_color() as
  select n.color, count(*) as total from notes n
  where n.owner = session.user_id
  group by n.color order by n.color limit 10;
policy notes_by_color: authenticated;
action add_note(title text, body text = '', color color = 'gray', pinned bool = false, due date = null, scan file = null) as
begin
  check length(:title) between 1 and 120 else 'title_length';
  let note_id = insert into notes (owner, title, body, color, pinned, due, scan)
    values (session.user_id, :title, :body, :color, :pinned, :due, :scan) returning id;
  return :note_id as id;
end;
policy add_note: authenticated;
action delete_note(id id) as
begin
  delete from notes where id = :id and owner = session.user_id;
end;
policy delete_note: authenticated;
table links (id id primary key, owner id not null references auth_user(id) on delete cascade, note_id id not null references notes(id) on delete cascade);
view find_notes(q text = null) as
  select n.id, n.title as label from notes n where n.owner = session.user_id and matches(n.title, :q)
  order by rank desc, n.id desc limit 10;
policy find_notes: authenticated;
action link_notes(notes json = null) as
begin
  delete from links where owner = session.user_id;
  insert into links (owner, note_id) select session.user_id, x.id from json_each(:notes, '') e
    join notes x on x.id = json_id(e.value, '') where x.owner = session.user_id;
end;
policy link_notes: authenticated;
action pin_note(id id) as
begin
  check exists (select 1 from notes n where n.id = :id and n.owner = session.user_id) else 'not_found';
  update notes set pinned = true where id = :id and owner = session.user_id;
end;
policy pin_note: authenticated;
action confirm(code text) as
begin
  check length(:code) = 6 and only(:code, '0123456789') else 'bad_code';
end;
policy confirm: authenticated;
action rate(score int) as
begin
  check :score between 1 and 5 else 'bad_score';
end;
policy rate: authenticated;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (q text = null, sort text = null, cursor text = null, day date = null)
  load notes = notes_list(q => :q, sort => :sort, cursor => :cursor)
  load stats = notes_by_color()
  render \"home.html\" layout \"base.html\";
";
    pub const BASE: &str = "<!doctype html>\n<html lang=\"en\">\n<head><title>Notes</title></head>\n<body><h1>Notes</h1>{{> content}}</body>\n</html>\n";
    pub const LOGIN: &str = "<form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" type=\"email\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Sign in</button></form>\n";
    /// `static/ada.png`, lu par l'exemple de `avatar`.
    pub const STATIC: (&str, &[u8]) = ("ada.png", b"\x89PNG\r\n\x1a\n");
}

const CONTEXT: &str = "Contexte des exemples : `[ui]` (budget de JavaScript monté pour la carte) et `[map]` ; `enum color ('gray','red','blue')` ; `table notes (id, owner, title, body, color, pinned bool, due date, scan file)` ; vue `notes_list(q)` en `page 20 sort (title, due)` ; actions `add_note(title, body, color, pinned, due, scan)` qui fait `return :note_id as id`, `delete_note(id)`, `pin_note(id)` (qui relit `find_notes` pour l'`id`), `link_notes(notes json)`, `confirm(code text)`, `rate(score int)` ; vue `find_notes(q)` (`id`, `label`, `limit 10`) ; `page \"/\" (q, sort, cursor, day date)` qui charge `notes = notes_list(q => :q, sort => :sort, cursor => :cursor)` et `stats = notes_by_color()` (`color`, `total` : `count(*)` par couleur, `limit 10`) dans un gabarit commun à `<html lang>`, `<title>` et `<h1>` ; fichier `static/ada.png`.";

const CONTEXT_EN: &str = "Context of the examples: `[ui]` (JavaScript budget raised for the map) and `[map]`; `enum color ('gray','red','blue')`; `table notes (id, owner, title, body, color, pinned bool, due date, scan file)`; view `notes_list(q)` as `page 20 sort (title, due)`; actions `add_note(title, body, color, pinned, due, scan)` that does `return :note_id as id`, `delete_note(id)`, `pin_note(id)` (which rereads `find_notes` for the `id`), `link_notes(notes json)`, `confirm(code text)`, `rate(score int)`; view `find_notes(q)` (`id`, `label`, `limit 10`); `page \"/\" (q, sort, cursor, day date)` that loads `notes = notes_list(q => :q, sort => :sort, cursor => :cursor)` and `stats = notes_by_color()` (`color`, `total`: `count(*)` per colour, `limit 10`) in a shared layout with `<html lang>`, `<title>` and `<h1>`; file `static/ada.png`.";

/// Options d'un composant : `groupe a|b` ; une option seule de son groupe,
/// nommée comme lui, s'écrit seule.
fn options(c: &Component) -> String {
    options_in(Lang::Fr, c)
}

fn options_in(lang: Lang, c: &Component) -> String {
    let groups: Vec<String> = c
        .groups
        .iter()
        .map(|(g, opts)| {
            let names: Vec<&str> = opts.iter().map(|o| o.0).collect();
            // Une seule option : son nom seul. « align center » se lisait
            // comme deux mots à écrire (rapport n° 64, m24).
            if names.len() == 1 {
                names[0].to_string()
            } else {
                format!("{g} {}", names.join("|"))
            }
        })
        .collect();
    if groups.is_empty() {
        if lang == Lang::En { "none" } else { "aucune" }.into()
    } else {
        groups.join(if lang == Lang::En { "; " } else { " ; " })
    }
}

fn elements(lang: Lang, c: &Component) -> String {
    let en = lang == Lang::En;
    let mut out: Vec<String> = c.elements.iter().map(|e| format!("`<{e}>`")).collect();
    if !c.input_types.is_empty() {
        let types: Vec<&str> = c.input_types.iter().copied().filter(|t| !t.is_empty()).collect();
        let bare = if c.input_types.contains(&"") {
            if en { "without `type` or " } else { "sans `type` ou " }
        } else {
            ""
        };
        out = vec![format!("`<input>` {bare}`type` {}", types.join(", "))];
    }
    out.join(if en { " or " } else { " ou " })
}

/// Le module JavaScript d'un composant : (option qui l'appelle, module).
fn module(c: &Component) -> Option<(Option<&'static str>, &'static scripts::Module)> {
    for m in scripts::MODULES {
        if c.base.contains(&m.class) {
            return Some((None, m));
        }
        for (_, opts) in c.groups {
            if let Some(o) = opts.iter().find(|o| o.1 == m.class) {
                return Some((Some(o.0), m));
            }
        }
    }
    None
}

/// Attributs que Lingot pose sur le composant écrit sans option.
fn set_by_lingot(c: &Component) -> Vec<&'static str> {
    let mut value = c.name.to_string();
    if components::ARGUMENT.iter().any(|a| a.0 == c.name) {
        value.push_str(" x");
    }
    if c.name == "icon" {
        value.push_str(" check");
    }
    let element = c.elements[0];
    let input_type = c.input_types.first().copied().filter(|t| !t.is_empty());
    let mut out: Vec<&'static str> = match components::expand(&value, element, input_type) {
        Ok(e) => e.attrs.iter().map(|a| a.0).collect(),
        Err(_) => Vec::new(),
    };
    if c.control {
        out.extend(["aria-invalid", "aria-describedby"]);
    }
    if c.name == "icon" {
        out.extend(["viewbox", "width", "height", "fill", "aria-hidden"]);
    }
    out
}

/// L'index : `[ui]`, une ligne par composant, règles communes, contexte.
pub fn index() -> String {
    index_in(Lang::Fr)
}

/// L'index dans une langue.
pub fn index_in(lang: Lang) -> String {
    let en = lang == Lang::En;
    let d = lingot_check::ir::UiConfig::default();
    let others: Vec<&str> = theme::THEMES.iter().copied().filter(|t| *t != d.theme).collect();
    let palettes: Vec<&str> = theme::PALETTES.iter().copied().filter(|p| *p != d.primary).collect();
    let mut out = if en {
        format!(
            "# Interface components\n\n`ui=\"<component> <option>...\"` on a native HTML element; Lingot writes the stylesheet (theme and utilities used). No `<script>` (the application's JavaScript: `lingot://recettes/modules-client`).\n\n## `[ui]` in `lingot.toml`\n\n- `theme = \"{}\"` (default) or {}.\n- `themes = \"lara nora\"`: other themes the visitor may choose, link `/_lingot/theme/<name>?then={{{{request.target}}}}`.\n- `primary = \"{}\"` (default) or {}.\n- `dark = \"{}\"` (default: follows the visitor's system, who does not toggle it; allows `dark:`), `light` or `dark`.\n- Budgets (E0521): `max_css_bytes = {}`, `max_css_gzip_bytes = {}`, `max_js_bytes = {}`, `max_js_gzip_bytes = {}`.\n\n## Components\n\nName, elements, options (one per group). Sheet: `{SHEET_PREFIX}<name>` or tool `ui_component`.\n\n",
            d.theme,
            others.join(", "),
            d.primary,
            palettes.join(", "),
            d.dark,
            d.max_css_bytes,
            d.max_css_gzip_bytes,
            d.max_js_bytes,
            d.max_js_gzip_bytes,
        )
    } else {
        format!(
            "# Composants d'interface\n\n`ui=\"<composant> <option>...\"` sur un élément HTML natif ; Lingot écrit la feuille (thème et utilitaires employés). Aucun `<script>` (JavaScript de l'application : `lingot://recettes/modules-client`).\n\n## `[ui]` dans `lingot.toml`\n\n- `theme = \"{}\"` (défaut) ou {}.\n- `themes = \"lara nora\"` : autres thèmes au choix du visiteur, lien `/_lingot/theme/<nom>?then={{{{request.target}}}}`.\n- `primary = \"{}\"` (défaut) ou {}.\n- `dark = \"{}\"` (défaut : suit le système du visiteur, qui ne le bascule pas ; permet `dark:`), `light` ou `dark`.\n- Budgets (E0521) : `max_css_bytes = {}`, `max_css_gzip_bytes = {}`, `max_js_bytes = {}`, `max_js_gzip_bytes = {}`.\n\n## Composants\n\nNom, éléments, options (une par groupe). Fiche : `{SHEET_PREFIX}<nom>` ou outil `ui_component`.\n\n",
            d.theme,
            others.join(", "),
            d.primary,
            palettes.join(", "),
            d.dark,
            d.max_css_bytes,
            d.max_css_gzip_bytes,
            d.max_js_bytes,
            d.max_js_gzip_bytes,
        )
    };
    for c in COMPONENTS {
        let els: Vec<String> = match c.input_types {
            [t] if !t.is_empty() => vec![format!("<input type=\"{t}\">")],
            _ => c.elements.iter().map(|e| format!("<{e}>")).collect(),
        };
        let opts = options_in(lang, c);
        out.push_str(&format!("- `{}` {}", c.name, els.join(" ")));
        if !c.groups.is_empty() {
            out.push_str(&format!("{}{opts}", if en { ": " } else { " : " }));
        }
        if let Some((_, m)) = module(c) {
            out.push_str(&format!(" (JS `{}`)", m.name));
        }
        out.push('\n');
    }
    let variants: Vec<String> = utilities::VARIANTS.iter().map(|v| format!("`{v}:`")).collect();
    if en {
        out.push_str(&format!(
            "\n## Common rules\n\n- Page: `<html lang>`, `<title>`, an `<h1>` outside `{{{{#if}}}}` and `{{{{#each}}}}`; `<img>`: `alt`, `width`, `height` (E0520). `<meta name=\"viewport\">`: set by Lingot if missing.\n- A literal `ui`, known component and options, one option per group (E0517); do not write what Lingot sets.\n- A `ui` field: a label (E0518); an error message `<small ui=\"error\">` right after it.\n- Tab icon: `<link rel=\"icon\" href=\"/static/icon.svg\">` in `<head>` (a file of `static/`); without it, the browser asks for `/favicon.ico`.\n- `class`: Tailwind 4 utilities of the subset, variants {} (E0519); families: `lingot://ui/classes`, one class: tool `ui_class`. No `ui-*`, no interpolation.\n\n{CONTEXT_EN}\n\nA complete screen: `lingot://recettes/ecran-crud`.\n",
            variants.join(" ")
        ));
        return out;
    }
    out.push_str(&format!(
        "\n## Règles communes\n\n- Page : `<html lang>`, `<title>`, un `<h1>` hors `{{{{#if}}}}` et `{{{{#each}}}}` ; `<img>` : `alt`, `width`, `height` (E0520). `<meta name=\"viewport\">` : posé par Lingot s'il manque.\n- `ui` littéral, composant et options connus, une option par groupe (E0517) ; ne pas écrire ce que Lingot pose.\n- Champ `ui` : un libellé (E0518) ; message d'erreur `<small ui=\"error\">` juste après.\n- Icône d'onglet : `<link rel=\"icon\" href=\"/static/icon.svg\">` dans `<head>` (fichier de `static/`) ; sans elle, le navigateur demande `/favicon.ico`.\n- `class` : utilitaires Tailwind 4 du sous-ensemble, variantes {} (E0519) ; familles : `lingot://ui/classes`, une classe : outil `ui_class`. Ni `ui-*`, ni interpolation.\n\n{CONTEXT}\n\nÉcran complet : `lingot://recettes/ecran-crud`.\n",
        variants.join(" ")
    ));
    out
}

/// Les utilitaires Tailwind en familles.
pub fn classes() -> String {
    classes_in(Lang::Fr)
}

/// Les utilitaires Tailwind en familles, dans une langue.
pub fn classes_in(lang: Lang) -> String {
    let tokens: Vec<String> = utilities::family_tokens()
        .iter()
        .map(|(l, v)| {
            if lang == Lang::En {
                format!("- `{l}`: {}", v.join(" "))
            } else {
                format!("- `{l}` : {}", v.join(" "))
            }
        })
        .collect();
    let variants: Vec<String> = utilities::VARIANTS.iter().map(|v| format!("`{v}:`")).collect();
    if lang == Lang::En {
        return format!(
            "# Lingot's Tailwind 4 classes\n\nA closed subset, with Tailwind 4 names and values. `{{a,b}}-{{x,y}}`: each combination; `a..b`: the integers from a to b.\n\n{}\n\nVariants, combinable: {} (`dark:` with `[ui] dark = \"auto\"`). No `[value]`, `/opacity`, `!` or negative value (E0519). One precise class: tool `ui_class`. A class of your own: declared in `static/*.css`, it is allowed.\n\n```\n{}```\n",
            tokens.join("\n"),
            variants.join(" "),
            utilities::families()
        );
    }
    format!(
        "# Classes Tailwind 4 de Lingot\n\nSous-ensemble fermé, noms et valeurs de Tailwind 4. `{{a,b}}-{{x,y}}` : chaque combinaison ; `a..b` : les entiers de a à b.\n\n{}\n\nVariantes, combinables : {} (`dark:` avec `[ui] dark = \"auto\"`). Ni `[valeur]`, ni `/opacité`, ni `!`, ni valeur négative (E0519). Une classe précise : outil `ui_class`. Une classe à toi : déclarée dans `static/*.css`, elle est admise.\n\n```\n{}```\n",
        tokens.join("\n"),
        variants.join(" "),
        utilities::families()
    )
}

/// Un alias suivi : (nom écrit, valeur de `ui`).
pub type Alias = (&'static str, &'static str);

/// Un nom de composant tel qu'un agent l'écrit : le composant, et l'alias
/// suivi s'il y en a un, avec sa valeur de `ui`.
///
/// Rapport n° 50, B9 : le nom est lu sans tenir compte de la casse
/// (`BUTTON`, `Modal`), comme le code d'une fiche d'erreur.
pub fn resolve(name: &str) -> Result<(&'static Component, Option<Alias>), String> {
    let name = name.trim().trim_start_matches("ui=").trim_matches('"').to_lowercase();
    let name = name.as_str();
    if let Some(c) = components::component(name) {
        return Ok((c, None));
    }
    if let Some((alias, target)) = components::ALIASES.iter().find(|a| a.0 == name)
        && let Some(c) = components::component(target.split(' ').next().unwrap_or(target))
    {
        return Ok((c, Some((alias, target))));
    }
    let all: Vec<String> = COMPONENTS.iter().map(|c| format!("`{}`", c.name)).collect();
    Err(match components::closest(name, COMPONENTS.iter().map(|c| c.name)) {
        Some(n) => format!(
            "unknown component `{}`; did you mean `{n}`? components: {}",
            lingot_ui::shown(name),
            all.join(", ")
        ),
        None => format!(
            "unknown component `{}`; components: {}",
            lingot_ui::shown(name),
            all.join(", ")
        ),
    })
}

/// La fiche d'un composant.
pub fn sheet(c: &Component) -> String {
    sheet_in(Lang::Fr, c)
}

/// Fiches de composants en anglais (#16, 29 décembre 2026) : les textes
/// français de `lingot_ui::guide`, ligne pour ligne (`req:` puis `rule:`,
/// dans l'ordre), vérifiés par `tests/english.rs`.
const GUIDE_EN: &str = include_str!("../resources/en/ui.txt");

/// (obligatoires, règles) anglais d'un composant.
pub fn guide_en(name: &str) -> Option<(Vec<&'static str>, Vec<&'static str>)> {
    let head = format!("## {name}\n");
    let start = if GUIDE_EN.starts_with(&head) {
        0
    } else {
        GUIDE_EN.find(&format!("\n{head}"))? + 1
    };
    let body = &GUIDE_EN[start + head.len()..];
    let end = if body.starts_with("## ") {
        0
    } else {
        body.find("\n## ").map_or(body.len(), |i| i + 1)
    };
    let body = &body[..end];
    let (mut req, mut rules) = (Vec::new(), Vec::new());
    for line in body.lines() {
        if let Some(r) = line.strip_prefix("req: ") {
            req.push(r);
        } else if let Some(r) = line.strip_prefix("rule: ") {
            rules.push(r);
        }
    }
    Some((req, rules))
}

/// La fiche d'un composant dans une langue.
pub fn sheet_in(lang: Lang, c: &Component) -> String {
    let en = lang == Lang::En;
    let mut out = format!(
        "# ui=\"{}\"\n\n{}\n\n- {} {}.\n",
        c.name,
        c.about,
        if en { "Element:" } else { "Élément :" },
        elements(lang, c)
    );
    if let Some((_, what, _)) = components::ARGUMENT.iter().find(|a| a.0 == c.name) {
        out.push_str(&if en {
            format!("- Argument, right after the name: {what}.\n")
        } else {
            format!("- Argument, juste après le nom : {what}.\n")
        });
    }
    if c.name == "icon" {
        out.push_str(if en {
            "- Argument, right after the name: the icon's name.\n"
        } else {
            "- Argument, juste après le nom : le nom de l'icône.\n"
        });
    }
    out.push_str(&if en {
        format!("- Options: {}.\n", options_in(lang, c))
    } else {
        format!("- Options : {}.\n", options(c))
    });
    let set = set_by_lingot(c);
    if !set.is_empty() {
        let list: Vec<String> = set.iter().map(|a| format!("`{a}`")).collect();
        out.push_str(&if en {
            format!("- Lingot sets {}: do not write them.\n", list.join(", "))
        } else {
            format!("- Lingot pose {} : ne les écris pas.\n", list.join(", "))
        });
    }
    if let Some((option, m)) = module(c) {
        let gz = lingot_ui::gzip::gzip(m.js.as_bytes()).len();
        if en {
            let when = option.map_or(String::new(), |o| format!(" with `{o}`"));
            out.push_str(&format!(
                "- JavaScript{when}: module `{}`, {} B ({gz} B gzip), on its pages only.\n",
                m.name,
                m.js.len()
            ));
        } else {
            let when = option.map_or(String::new(), |o| format!(" avec `{o}`"));
            out.push_str(&format!(
                "- JavaScript{when} : module `{}`, {} o ({gz} o gzip), sur ses seules pages.\n",
                m.name,
                m.js.len()
            ));
        }
    }
    let g = guide::guide(c.name);
    let english = if en { guide_en(c.name) } else { None };
    let mut required: Vec<String> = Vec::new();
    if c.control {
        required.push(
            if en {
                "a non-empty label (E0518)"
            } else {
                "un libellé non vide (E0518)"
            }
            .into(),
        );
    }
    if let Some(g) = g {
        required.extend(g.required.iter().enumerate().map(|(i, r)| {
            let what = english.as_ref().and_then(|e| e.0.get(i).copied()).unwrap_or(r.what);
            format!("{what} ({})", r.code)
        }));
    }
    if !required.is_empty() {
        out.push_str(&if en {
            format!("- Required: {}.\n", required.join("; "))
        } else {
            format!("- Obligatoire : {}.\n", required.join(" ; "))
        });
    }
    if let Some(g) = g {
        for (i, (code, rule)) in g.rules.iter().enumerate() {
            let rule = english.as_ref().and_then(|e| e.1.get(i).copied()).unwrap_or(rule);
            if code.is_empty() {
                out.push_str(&format!("- {rule}.\n"));
            } else {
                out.push_str(&format!("- {rule} ({code}).\n"));
            }
        }
        out.push_str(&format!("\n```html\n{}\n```\n", g.example));
    }
    out
}

/// Fiche lue par son URI ; le nom, sans tenir compte de la casse.
pub fn read(uri: &str) -> Option<String> {
    read_in(Lang::Fr, uri)
}

/// Fiche lue par son URI, dans une langue.
pub fn read_in(lang: Lang, uri: &str) -> Option<String> {
    let name = uri.strip_prefix(SHEET_PREFIX)?;
    components::component(&name.to_ascii_lowercase()).map(|c| sheet_in(lang, c))
}

/// `ui_component` rend au plus ce nombre de fiches par appel.
pub const MAX_NAMES: usize = 8;
/// Entrée la plus longue de `ui_component` et `ui_class`, en octets.
pub const MAX_INPUT: usize = 4096;

/// Précision donnée avec un alias ambigu : (alias, autre composant).
const ALIAS_NOTES: &[(&str, &str)] = &[(
    "dropdown",
    "pour un choix dans un formulaire : `<select ui=\"select\">`",
)];
const ALIAS_NOTES_EN: &[(&str, &str)] = &[("dropdown", "for a choice in a form: `<select ui=\"select\">`")];

/// Outil `ui_component` : une ou plusieurs fiches. `Err` : message.
///
/// Rapport n° 50, B2, B10, B11 : les noms sont séparés par tout blanc ou
/// une virgule, dédoublonnés (après alias), au plus [`MAX_NAMES`] ; tous
/// les noms inconnus sont cités.
pub fn component_tool(names: &str) -> Result<String, String> {
    component_tool_in(Lang::Fr, names)
}

/// Outil `ui_component` dans une langue.
pub fn component_tool_in(lang: Lang, names: &str) -> Result<String, String> {
    if names.len() > MAX_INPUT {
        return Err(format!(
            "`name` is {} bytes long; name at most {MAX_NAMES} components, separated by spaces",
            names.len()
        ));
    }
    let mut words: Vec<String> = Vec::new();
    for w in names.split(|c: char| c.is_whitespace() || c == ',') {
        let w = w.to_lowercase();
        if !w.is_empty() && !words.contains(&w) {
            words.push(w);
        }
    }
    if words.len() > MAX_NAMES {
        return Err(format!(
            "{} different names; ask for at most {MAX_NAMES} components per call",
            words.len()
        ));
    }
    let mut found: Vec<(&'static Component, Option<Alias>)> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for name in &words {
        match resolve(name) {
            Ok((c, alias)) => {
                if !found.iter().any(|f| f.0.name == c.name) {
                    found.push((c, alias));
                }
            }
            Err(e) => {
                if !unknown.contains(&e) {
                    unknown.push(e);
                }
            }
        }
    }
    if !unknown.is_empty() {
        if unknown.len() == 1 {
            return Err(unknown.remove(0));
        }
        // Chaque message finit par la liste des composants : elle n'est
        // dite qu'une fois.
        let all: Vec<String> = COMPONENTS.iter().map(|c| format!("`{}`", c.name)).collect();
        let tail = format!("; components: {}", all.join(", "));
        let heads: Vec<&str> = unknown.iter().map(|e| e.strip_suffix(&tail).unwrap_or(e)).collect();
        return Err(format!("{}{tail}", heads.join("; ")));
    }
    if found.is_empty() {
        return Err("name a component, `dialog`, or several separated by spaces".into());
    }
    let mut out = Vec::new();
    for (c, alias) in found {
        let mut text = String::new();
        if let Some((a, target)) = alias {
            text.push_str(&format!("`{a}` → `ui=\"{target}\"`"));
            if lang == Lang::En {
                if let Some((_, note)) = ALIAS_NOTES_EN.iter().find(|n| n.0 == a) {
                    text.push_str(&format!("; {note}"));
                }
            } else if let Some((_, note)) = ALIAS_NOTES.iter().find(|n| n.0 == a) {
                text.push_str(&format!(" ; {note}"));
            }
            text.push_str("\n\n");
        }
        text.push_str(&sheet_in(lang, c));
        out.push(text);
    }
    Ok(out.join("\n"))
}

/// L'outil `ui_icon` (banc n° 2, 11 décembre 2026) : juge des noms d'icône
/// comme `lingot check` (E0517), sans écrire de gabarit ni lire les deux
/// recettes qui les listent.
pub fn icon_tool(names: &str) -> Result<String, String> {
    if names.len() > MAX_INPUT {
        return Err(format!(
            "`name` is {} bytes long; check at most {MAX_INPUT} bytes of names per call",
            names.len()
        ));
    }
    // Rapport n° 62, m12 : aucun nom, rien n'est jugé ; `{"ok":true}` le
    // laissait croire.
    if names.split(|c: char| c.is_whitespace() || c == ',').all(str::is_empty) {
        return Err(
            "`name` holds no icon name; write one or several separated by spaces: `heart trash comment`".into(),
        );
    }
    let unknown: Vec<String> = names
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|n| !n.is_empty() && lingot_ui::icons::get(n).is_none())
        .map(|n| {
            format!(
                "{{\"icon\":{},\"fix\":{}}}",
                json_str(&lingot_ui::shown(n)),
                json_str(&lingot_ui::icons::suggest(n))
            )
        })
        .collect();
    Ok(if unknown.is_empty() {
        "{\"ok\":true}".into()
    } else {
        format!("{{\"ok\":false,\"unknown\":[{}]}}", unknown.join(","))
    })
}

/// Outil `ui_class` : le jugement de `lingot check` sur chaque classe.
/// `Err` : entrée démesurée (rapport n° 50, B3) ; la classe renvoyée en
/// écho est tronquée comme dans les messages.
pub fn class_tool(classes: &str, dark: bool) -> Result<String, String> {
    if classes.len() > MAX_INPUT {
        return Err(format!(
            "`class` is {} bytes long; judge at most {MAX_INPUT} bytes of classes per call",
            classes.len()
        ));
    }
    if classes.trim().is_empty() {
        return Err(
            "`class` holds no class; write one or a whole `class` attribute: `flex gap-4 md:grid-cols-2`".into(),
        );
    }
    let refused: Vec<String> = classes
        .split_ascii_whitespace()
        .filter_map(|c| {
            lingot_check::ui::class_verdict(c, dark).err().map(|(msg, fix)| {
                format!(
                    "{{\"class\":{},\"message\":{},\"fix\":{}}}",
                    json_str(&lingot_ui::shown(c)),
                    json_str(&msg),
                    json_str(&fix)
                )
            })
        })
        .collect();
    Ok(if refused.is_empty() {
        "{\"ok\":true}".into()
    } else {
        format!("{{\"ok\":false,\"refused\":[{}]}}", refused.join(","))
    })
}

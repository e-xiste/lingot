//! Rapport n° 57 (10 décembre 2026), ce que le compilateur juge :
//! `{{markdown}}` là où un bloc ne va pas, y compris par une inclusion ou
//! par la mise en page (M2) ; libellés de la barre Markdown (m3, m4) ; le
//! message d'un champ Markdown inclus dans une zone (m5) ; une cellule
//! éditable venue d'une inclusion (m6) ; le nom d'une grille (m9).

use lingot_check::{SourceSet, check};

const SOURCE: &str = "
table notes (id id primary key, title text not null, body text not null default '', version int not null default 0);
view all_notes() as select n.id, n.title, n.body, n.version from notes n order by n.id limit 50 scan (notes);
policy all_notes: public;
action rename_note(id id, version int, title text) as
begin
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set title = :title, version = :version + 1 where id = :id;
end;
policy rename_note: public unscoped (notes);
action write_body(id id, body text) as
begin
  update notes set body = :body where id = :id;
end;
policy write_body: public unscoped (notes);
page \"/\" () load notes = all_notes() render \"p.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><title>T</title></head><body>{{> content}}</body></html>";
const TEXTS: &str = "data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\"";
const LABELS: &str = "Formatting|Bold|Italic|Link|Heading|Bulleted list|Numbered list|Quote|Code|Preview";

fn errors(base: &str, page: &str, parts: &[(&str, &str)]) -> Vec<(String, String, String)> {
    let mut templates = vec![
        ("base.html".to_string(), base.to_string()),
        ("p.html".to_string(), format!("<h1>Notes</h1>{page}")),
    ];
    templates.extend(parts.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    let set = SourceSet {
        toml: Some("name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n[ui]\n".into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates,
        ..Default::default()
    };
    check(&set)
        .errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone(), e.fix.clone()))
        .collect()
}

fn page(p: &str) -> Vec<(String, String, String)> {
    errors(BASE, p, &[])
}

const MD: &str = "{{#each notes.rows as n}}{{markdown n.body}}{{/each}}";

#[test]
fn m2_markdown_where_no_block_goes_directly() {
    for (open, close) in [
        ("<table>", "</table>"),
        ("<table><tr>", "</tr></table>"),
        ("<ul>", "</ul>"),
        ("<select aria-label=\"x\">", "</select>"),
        ("<template>", "</template>"),
        ("<noscript>", "</noscript>"),
        ("<div><noscript><div>", "</div></noscript></div>"),
    ] {
        let e = page(&format!("{open}{MD}{close}"));
        assert!(e.iter().any(|x| x.0 == "E0120" && !x.2.is_empty()), "{open}: {e:?}");
    }
    // Dans une cellule, un élément de liste, une définition : admis.
    for ok in [
        format!("<table><tr><td>{MD}</td></tr></table>"),
        format!("<ul><li>{MD}</li></ul>"),
        format!("<dl><dt>A</dt><dd>{MD}</dd></dl>"),
        format!("<article>{MD}</article>"),
    ] {
        assert_eq!(page(&ok), vec![], "{ok}");
    }
}

#[test]
fn m2_markdown_brought_by_an_inclusion_or_the_layout() {
    let part = [("_part.html", "{{#each notes.rows as n}}{{markdown n.body}}{{/each}}")];
    for host in [
        "<p>{{> part}}</p>",
        "<a href=\"/\">{{> part}}</a>",
        "<ul>{{> part}}</ul>",
    ] {
        let e = errors(BASE, host, &part);
        assert!(
            e.iter()
                .any(|x| x.0 == "E0120" && x.1.contains("`{{> part}}`") && x.1.contains("_part.html")),
            "{host}: {e:?}"
        );
    }
    // À deux niveaux : `_outer.html` inclut `_part.html`.
    let e = errors(
        BASE,
        "<p>{{> outer}}</p>",
        &[("_outer.html", "<div>{{> part}}</div>"), part[0]],
    );
    assert!(e.iter().any(|x| x.0 == "E0120"), "{e:?}");
    // Là où un bloc va : admis.
    assert_eq!(errors(BASE, "<article>{{> part}}</article>", &part), vec![]);
    // La mise en page écrit `{{> content}}` dans un `<p>`.
    let layout =
        "<!doctype html><html lang=\"en\"><head><title>T</title></head><body><p>{{> content}}</p></body></html>";
    let e = errors(layout, MD, &[]);
    assert!(
        e.iter()
            .any(|x| x.0 == "E0120" && x.1.contains("`{{> content}}`") && x.2.contains("<main>")),
        "{e:?}"
    );
    // La même mise en page, sans Markdown dans la page : admise.
    assert_eq!(errors(layout, "", &[]), vec![]);
}

fn field(labels: &str) -> String {
    format!(
        "{{{{#each notes.rows as n}}}}<form ui=\"form\" lingot-action=\"write_body\" {TEXTS}><input type=\"hidden\" name=\"id\" value=\"{{{{n.id}}}}\">\
<textarea ui=\"textarea markdown\" name=\"body\" aria-label=\"Text\" data-markdown-labels=\"{labels}\">{{{{n.body}}}}</textarea>\
<button ui=\"button\">Save</button></form>{{{{/each}}}}"
    )
}

#[test]
fn m3_m4_labels_of_the_toolbar() {
    assert_eq!(page(&field(LABELS)), vec![]);
    // Un libellé en `&nbsp;`, un autre sans largeur.
    let blank = "Formatting|Bold|&nbsp;|Link|Heading|Bulleted list|Numbered list|Quote|Code|&#8203;";
    let e = page(&field(blank));
    assert!(
        e.iter().any(|x| x.0 == "E0518" && x.1.contains("names 8 of the 10")),
        "{e:?}"
    );
    // Une valeur de la page : le nombre de parties n'est pas connu.
    let e = page(&field("{{n.title}}"));
    assert!(
        e.iter()
            .any(|x| x.0 == "E0518" && x.1.contains("reads a value of the page") && !x.2.is_empty()),
        "{e:?}"
    );
}

#[test]
fn m5_a_markdown_field_included_in_a_live_zone_is_named() {
    let e = errors(
        BASE,
        "<div lingot-live>{{> editor}}</div>",
        &[("_editor.html", &field(LABELS))],
    );
    assert!(
        e.iter()
            .any(|x| x.0 == "E0517" && x.1.contains("holds a Markdown field") && x.2.contains("`markdown`")),
        "{e:?}"
    );
}

const CELL: &str = "<td><form ui=\"form\" lingot-action=\"rename_note\" data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\" data-form-kept=\"Yours:\" data-form-conflict=\"Changed.\">\
<input type=\"hidden\" name=\"id\" value=\"{{n.id}}\"><input type=\"hidden\" name=\"version\" value=\"{{n.version}}\">\
<input ui=\"input\" name=\"title\" value=\"{{n.title}}\" aria-labelledby=\"h\"><button ui=\"button\">Save</button></form></td>";

fn grid(attrs: &str, row: &str) -> String {
    format!(
        "<table ui=\"datatable editable\"{attrs}><thead><tr><th id=\"h\">Title</th></tr></thead><tbody>{{{{#each notes.rows as n}}}}<tr>{row}</tr>{{{{/each}}}}</tbody></table>"
    )
}

#[test]
fn m6_a_cell_from_an_inclusion_is_named() {
    let e = errors(
        BASE,
        &grid(" aria-label=\"Notes\"", "{{> cell}}"),
        &[("_cell.html", CELL)],
    );
    assert!(
        e.iter()
            .any(|x| x.0 == "E0517" && x.1.contains("cells come from `{{> cell}}`")),
        "{e:?}"
    );
}

#[test]
fn m9_an_editable_grid_has_a_name() {
    assert_eq!(page(&grid(" aria-label=\"Notes\"", CELL)), vec![]);
    assert_eq!(
        page(&format!(
            "<h2 id=\"t\">Notes</h2>{}",
            grid(" aria-labelledby=\"t\"", CELL)
        )),
        vec![]
    );
    for attrs in ["", " aria-label=\"\"", " aria-label=\"&nbsp;\""] {
        let e = page(&grid(attrs, CELL));
        assert!(
            e.iter().any(|x| x.0 == "E0518" && x.1.contains("has no name")),
            "{attrs}: {e:?}"
        );
    }
    // `aria-labelledby` vers un `id` absent.
    let e = page(&grid(" aria-labelledby=\"nope\"", CELL));
    assert!(!e.is_empty(), "{e:?}");
}

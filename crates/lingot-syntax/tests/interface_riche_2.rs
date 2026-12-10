//! Interface riche, tranche 2 (10 décembre 2026) : le tableau éditable
//! (`ui="datatable editable"`), le champ Markdown (`ui="textarea markdown"`)
//! et `{{markdown x}}`, règles vérifiées à la lecture du gabarit.

use lingot_syntax::parse_template;
use lingot_syntax::template::{EscCtx, TNode};

fn errs(src: &str) -> Vec<lingot_syntax::Diagnostic> {
    parse_template(0, "t.html", src).1
}

fn refused(src: &str, code: &str, msg: &str) {
    let e = errs(src);
    let e = e.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty());
}

fn accepted(src: &str) {
    let e = errs(src);
    assert!(e.is_empty(), "{src}: {e:?}");
}

const TEXTS: &str = r#" data-form-offline="Offline." data-form-failed="Failed." data-form-expired="Expired.""#;

fn cell(fields: &str) -> String {
    format!(
        r#"<td><form ui="form" lingot-action="rename_note"{TEXTS}><input type="hidden" name="id" value="{{{{n.id}}}}">{fields}<button ui="button small">Save</button></form></td>"#
    )
}

// Rapport n° 57, m9 (10 décembre 2026) : une grille éditable a un nom.
fn table(cells: &str) -> String {
    format!(
        r#"<table ui="datatable editable" aria-label="Notes"><thead><tr><th id="h">Title</th></tr></thead><tbody>{{{{#each notes.rows as n}}}}<tr>{cells}</tr>{{{{/each}}}}</tbody></table>"#
    )
}

const TITLE: &str = r#"<input ui="input" name="title" value="{{n.title}}" aria-labelledby="h">"#;

#[test]
fn an_editable_cell_is_a_form_with_one_visible_field_and_a_button() {
    accepted(&table(&cell(TITLE)));
    // Une case cochée ou non : deux branches, une seule colonne.
    accepted(&table(&cell(
        r#"{{#if n.done}}<input type="checkbox" ui="checkbox" name="done" checked aria-label="Done">{{else}}<input type="checkbox" ui="checkbox" name="done" aria-label="Done">{{/if}}"#,
    )));
    // Une colonne qui n'est pas éditable reste du texte.
    accepted(&table(&format!("<td>{{{{n.title}}}}</td>{}", cell(TITLE))));
}

#[test]
fn an_editable_table_refuses_what_it_could_not_edit_like_a_spreadsheet() {
    refused(
        &table("<td>{{n.title}}</td>"),
        "E0517",
        "an editable `ui=\"datatable\"` without an editable cell",
    );
    refused(
        &table(&cell("")),
        "E0517",
        "the form of an editable cell has no visible field",
    );
    refused(
        &table(&cell(&format!(
            r#"{TITLE}<input ui="input" name="words" aria-label="Words">"#
        ))),
        "E0517",
        "the form of an editable cell edits 2 columns",
    );
    refused(
        &table(&cell(r#"<input name="title" aria-label="Title">"#)),
        "E0517",
        "the `<input>` of an editable cell has no `ui`",
    );
    refused(
        &table(&cell(TITLE).replace(r#"<button ui="button small">Save</button>"#, "")),
        "E0517",
        "the form of an editable cell has no button",
    );
    refused(
        &table(&format!(r#"<td>{TITLE}</td>{}"#, cell(TITLE))),
        "E0517",
        "a `<input>` of an editable `ui=\"datatable\"` outside the form of a cell",
    );
    refused(
        &table(&format!(
            r#"<td><div><form ui="form" lingot-action="rename_note"{TEXTS}>{TITLE}<button ui="button">Save</button></form></div></td>"#
        )),
        "E0517",
        "a form of an editable `ui=\"datatable\"` outside a cell",
    );
    refused(
        &table(&format!(
            r#"<td><form lingot-action="rename_note">{TITLE}<button ui="button">Save</button></form></td>"#
        )),
        "E0517",
        "the form of an editable cell is not a `ui=\"form\"`",
    );
    let inner = table(&cell(TITLE));
    refused(
        &table(&format!("<td>{inner}</td>")),
        "E0517",
        "an editable `ui=\"datatable\"` inside another",
    );
}

const LABELS: &str = "Formatting|Bold|Italic|Link|Heading|Bulleted list|Numbered list|Quote|Code|Preview";

#[test]
fn a_markdown_field_names_its_toolbar_in_the_language_of_the_page() {
    let field = |attrs: &str| {
        format!(
            r#"<form ui="form" lingot-action="save"{TEXTS}><label ui="label">Text <textarea ui="textarea markdown" name="body"{attrs}></textarea></label><button ui="button">Save</button></form>"#
        )
    };
    accepted(&field(&format!(r#" data-markdown-labels="{LABELS}""#)));
    accepted(&field(r#" data-markdown-labels="{{t 'editor.labels'}}""#));
    refused(&field(""), "E0518", "the toolbar of a Markdown field has no labels");
    refused(
        &field(r#" data-markdown-labels="""#),
        "E0518",
        "`data-markdown-labels` is empty",
    );
    refused(
        &field(r#" data-markdown-labels="Formatting|Bold""#),
        "E0518",
        "`data-markdown-labels` names 2 of the 10 parts of the toolbar",
    );
    refused(
        &format!(r#"<textarea ui="textarea" name="body" data-markdown-labels="{LABELS}"></textarea>"#),
        "E0517",
        "`data-markdown-labels` outside a `<textarea ui=\"textarea markdown\">`",
    );
    refused(
        &format!(
            r#"<div lingot-live><textarea ui="textarea markdown" name="body" aria-label="Text" data-markdown-labels="{LABELS}"></textarea></div>"#
        ),
        "E0517",
        "a Markdown field inside a `lingot-live` zone",
    );
}

fn has_markdown(nodes: &[TNode]) -> bool {
    nodes.iter().any(|n| match n {
        TNode::Out { ctx, .. } => *ctx == EscCtx::Markdown,
        TNode::If { then, els, .. } => has_markdown(then) || has_markdown(els),
        TNode::Each { body, els, .. } => has_markdown(body) || has_markdown(els),
        _ => false,
    })
}

#[test]
fn markdown_is_a_block_written_where_a_div_goes() {
    let (t, e) = parse_template(0, "t.html", "<article>{{markdown note.body}}</article>");
    assert!(e.is_empty(), "{e:?}");
    assert!(has_markdown(&t.nodes));
    assert_eq!(t.markdown.len(), 1);
    refused(
        "<p>{{markdown note.body}}</p>",
        "E0120",
        "`{{markdown}}` inside an element that holds only text (`<p>`, `<a>`, `<code>`, `<span>`, `<button>`, a heading...)",
    );
    refused(
        "<textarea name=\"x\">{{markdown note.body}}</textarea>",
        "E0120",
        "`{{markdown}}` inside `<title>`, `<textarea>` or `<option>`",
    );
    refused(
        r#"<a title="{{markdown note.body}}">x</a>"#,
        "E0501",
        "`{{markdown}}` in the attribute `title`",
    );
    refused(
        "<div>{{markdown note..body}}</div>",
        "E0120",
        "`{{markdown note..body}}` does not name a value",
    );
}

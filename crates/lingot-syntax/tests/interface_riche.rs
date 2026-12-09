//! Interface riche, tranche 1 (9 décembre 2026) : `<form ui="form">` et
//! `ui="form autosave"`, règles vérifiées à la lecture du gabarit.

use lingot_syntax::parse_template;
use lingot_syntax::template::TNode;

fn errs(src: &str) -> Vec<lingot_syntax::Diagnostic> {
    parse_template(0, "t.html", src).1
}

fn refused(src: &str, code: &str, msg: &str) {
    let e = errs(src);
    let e = e.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty());
}

const OFFLINE: &str = r#" data-form-offline="Not sent: offline.""#;
const SAVING: &str = r#" data-form-saving="Saving…" data-form-saved="Saved" data-form-conflict="Changed elsewhere.""#;

fn form(ui: &str, attrs: &str) -> String {
    format!(
        r#"<form ui="{ui}" lingot-action="save"{attrs}><label ui="label">Title <input ui="input" name="title"></label><small ui="error">Too long.</small><button ui="button">Save</button></form>"#
    )
}

#[test]
fn a_form_component_is_a_lingot_action_form_with_its_texts() {
    let (t, e) = parse_template(0, "t.html", &form("form", OFFLINE));
    assert!(e.is_empty(), "{e:?}");
    let f = &t.forms[0];
    assert!(f.enhanced && !f.autosave && f.keyed);
    assert!(t.ui.iter().any(|u| u.component == "form" && u.classes == ["ui-form"]));
    let (t, e) = parse_template(0, "t.html", &form("form autosave", &format!("{OFFLINE}{SAVING}")));
    assert!(e.is_empty(), "{e:?}");
    assert!(t.forms[0].autosave);
    // Un message traduit vaut un texte.
    assert!(errs(&form("form", r#" data-form-offline="{{t 'form.offline'}}""#)).is_empty());

    refused(
        &form("form", ""),
        "E0518",
        "a `<form ui=\"form\">` without `data-form-offline`",
    );
    refused(
        &form("form", r#" data-form-offline=" ""#),
        "E0518",
        "`data-form-offline` is empty",
    );
    refused(
        &form("form autosave", OFFLINE),
        "E0518",
        "a `<form ui=\"form autosave\">` without `data-form-saving`",
    );
    refused(
        &form("form", &format!("{OFFLINE}{SAVING}")),
        "E0517",
        "`data-form-saving` on a form without `autosave`",
    );
    refused(
        r#"<form ui="form" method="get" action="/search" data-form-offline="x"><input name="q" aria-label="Search"></form>"#,
        "E0517",
        "a `ui=\"form\"` without `lingot-action`",
    );
    refused(
        r#"<div lingot-data-x data-form-offline="x"></div>"#,
        "E0517",
        "`data-form-offline` outside a `<form ui=\"form\">`",
    );
    refused(
        &format!("<div lingot-live>{}</div>", form("form", OFFLINE)),
        "E0517",
        "a `ui=\"form\"` inside a `lingot-live` zone",
    );
    refused(
        &form("form live", OFFLINE),
        "E0517",
        "unknown option `live` for component `form`",
    );
    refused(
        r#"<div ui="form"></div>"#,
        "E0517",
        "component `form` does not go on `<div>`",
    );
}

/// Les textes de la page dans le gabarit compilé.
fn texts(nodes: &[TNode], out: &mut String) {
    for n in nodes {
        match n {
            TNode::Text(t) => out.push_str(t),
            TNode::If { then, els, .. } => {
                out.push_str("{{#if}}");
                texts(then, out);
                out.push_str("{{else}}");
                texts(els, out);
                out.push_str("{{/if}}");
            }
            TNode::Form { attrs, .. } => {
                out.push_str("<form");
                texts(attrs, out);
                out.push('>');
            }
            _ => {}
        }
    }
}

#[test]
fn an_error_message_of_a_form_component_is_also_rendered_hidden() {
    let (t, e) = parse_template(0, "t.html", &form("form", OFFLINE));
    assert!(e.is_empty(), "{e:?}");
    let mut out = String::new();
    texts(&t.nodes, &mut out);
    // Échec sur le champ : le message à `id`, nommé par le champ ; sinon, le
    // même message caché, sans `id` (une page en a plusieurs copies).
    assert!(
        out.contains(r#"{{#if}}<small class="ui-error" id="save-title-error">Too long.</small>{{else}}<small class="ui-error" hidden>Too long.</small>{{/if}}"#),
        "{out}"
    );
    assert!(
        out.contains(r#"<form data-form-offline="Not sent: offline." class="ui-form">"#),
        "{out}"
    );
    // Sans le composant, rien ne change : le message n'existe qu'après un
    // échec.
    let (t, e) = parse_template(
        0,
        "t.html",
        r#"<form lingot-action="save"><label ui="label">Title <input ui="input" name="title"></label><small ui="error">Too long.</small></form>"#,
    );
    assert!(e.is_empty(), "{e:?}");
    let mut out = String::new();
    texts(&t.nodes, &mut out);
    assert!(
        out.contains(r#"id="save-title-error">Too long.</small>{{else}}{{/if}}"#),
        "{out}"
    );
    assert!(!t.forms[0].enhanced);
}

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

/// Rapport n° 54 : textes requis depuis sur tout `ui="form"` (refus
/// définitif, session expirée), et la copie gardée avec `autosave`. Le
/// gabarit de ces tests les porte, avant les attributs de chaque cas.
const REQUIRED: &str = r#" data-form-failed="Not sent." data-form-expired="Session expired.""#;
const KEPT: &str = r#" data-form-kept="Your text, not saved:""#;

fn form(ui: &str, attrs: &str) -> String {
    let required = if ui.split_ascii_whitespace().any(|w| w == "autosave") {
        format!("{REQUIRED}{KEPT}")
    } else {
        REQUIRED.to_string()
    };
    bare_form(ui, &format!("{required}{attrs}"))
}

fn bare_form(ui: &str, attrs: &str) -> String {
    format!(
        r#"<form ui="{ui}" lingot-action="save"{attrs}><label ui="label">Title <input ui="input" name="title"></label><small ui="error">Too long.</small><button ui="button">Save</button></form>"#
    )
}

#[test]
fn a_form_has_the_texts_of_a_refusal_and_of_an_expired_session() {
    let all = format!("{REQUIRED}{OFFLINE}");
    assert!(errs(&bare_form("form", &all)).is_empty());
    refused(
        &bare_form("form", OFFLINE),
        "E0518",
        "a `<form ui=\"form\">` without `data-form-failed`",
    );
    refused(
        &bare_form("form", &format!(r#"{OFFLINE} data-form-failed="Not sent.""#)),
        "E0518",
        "a `<form ui=\"form\">` without `data-form-expired`",
    );
    refused(
        &bare_form("form", &all.replace("Not sent.", "&nbsp;")),
        "E0518",
        "`data-form-failed` is empty",
    );
    refused(
        &bare_form("form", &all.replace("Session expired.", " ")),
        "E0518",
        "`data-form-expired` is empty",
    );
    // Un message traduit vaut un texte.
    assert!(
        errs(&bare_form(
            "form",
            r#" data-form-offline="{{t 'f.offline'}}" data-form-failed="{{t 'f.failed'}}" data-form-expired="{{t 'f.expired'}}""#
        ))
        .is_empty()
    );
    // Hors d'un formulaire `ui="form"` : refusés.
    for attr in [
        "data-form-failed",
        "data-form-expired",
        "data-form-gone",
        "data-form-too-large",
        "data-form-kept",
    ] {
        refused(
            &format!(r#"<p {attr}="x">x</p>"#),
            "E0517",
            &format!("`{attr}` outside a `<form ui=\"form\">`"),
        );
    }
}

#[test]
fn the_texts_of_a_missing_row_and_of_a_large_body_are_optional_but_not_empty() {
    assert!(errs(&form("form", OFFLINE)).is_empty());
    let both = format!(r#"{OFFLINE} data-form-gone="This draft no longer exists." data-form-too-large="Too long.""#);
    assert!(errs(&form("form", &both)).is_empty());
    refused(
        &form("form", &format!(r#"{OFFLINE} data-form-gone="""#)),
        "E0518",
        "`data-form-gone` is empty",
    );
    refused(
        &form("form", &format!("{OFFLINE} data-form-too-large")),
        "E0518",
        "`data-form-too-large` is empty",
    );
}

#[test]
fn an_autosave_keeps_a_label_for_the_text_it_could_not_save() {
    let texts = format!("{REQUIRED}{OFFLINE}{SAVING}");
    assert!(errs(&bare_form("form autosave", &format!("{texts}{KEPT}"))).is_empty());
    refused(
        &bare_form("form autosave", &texts),
        "E0518",
        "a `<form ui=\"form autosave\">` without `data-form-kept`",
    );
    refused(
        &bare_form("form autosave", &format!(r#"{texts} data-form-kept="  ""#)),
        "E0518",
        "`data-form-kept` is empty",
    );
    // Sans `autosave`, admis (non vide).
    assert!(errs(&form("form", &format!("{OFFLINE}{KEPT}"))).is_empty());
    refused(
        &form("form", &format!(r#"{OFFLINE} data-form-kept="""#)),
        "E0518",
        "`data-form-kept` is empty",
    );
}

#[test]
fn an_option_written_twice_has_one_correction() {
    let e = errs(&form("form autosave autosave", &format!("{OFFLINE}{SAVING}")));
    let e = e.first().expect("refused");
    assert_eq!(e.code, "E0517");
    assert_eq!(e.message, "option `autosave` is written twice");
    assert_eq!(e.fix, "write `autosave` once: `ui=\"form autosave\"`");
}

#[test]
fn the_component_and_its_options_are_part_of_the_shape_of_a_template() {
    let shape = |ui: &str| {
        parse_template(0, "t.html", &form(ui, &format!("{OFFLINE}{SAVING}")))
            .0
            .shape
    };
    assert!(
        shape("form autosave")
            .iter()
            .any(|s| s == "<form ui=\"form autosave\">")
    );
    // Aux blancs près.
    assert_eq!(shape("form autosave"), shape(" form \t autosave "));
    assert_ne!(shape("form autosave"), {
        let (t, _) = parse_template(0, "t.html", &form("form", OFFLINE));
        t.shape
    });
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
        "a `ui=\"form\"` inside a `lingot-live` zone has a field to fill",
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
        out.contains(r#"<form data-form-failed="Not sent." data-form-expired="Session expired." data-form-offline="Not sent: offline." class="ui-form">"#),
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

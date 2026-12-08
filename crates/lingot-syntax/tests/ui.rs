//! Composants `ui="..."` dans les gabarits (8 décembre 2026).

use lingot_syntax::parse_template;
use lingot_syntax::template::{TExpr, TNode, Template};

fn parse(src: &str) -> Template {
    let (t, errs) = parse_template(0, "t.html", src);
    assert!(errs.is_empty(), "{errs:?}");
    t
}

fn err(src: &str) -> (String, String, String) {
    let (_, errs) = parse_template(0, "t.html", src);
    let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
    (e.code.to_string(), e.message.clone(), e.fix.clone())
}

/// Le texte rendu quand `error_field` vaut `failed` (ou rien).
fn render(nodes: &[TNode], failed: Option<&str>) -> String {
    let mut out = String::new();
    for n in nodes {
        match n {
            TNode::Text(t) => out.push_str(t),
            TNode::If { cond, then, els, .. } => {
                let yes = match cond {
                    TExpr::Eq(a, b) => match (a.as_ref(), b.as_ref()) {
                        (TExpr::Path(p, _), TExpr::Str(s)) if p == &["request", "error_field"] => {
                            failed == Some(s.as_str())
                        }
                        _ => false,
                    },
                    _ => false,
                };
                out.push_str(&render(if yes { then } else { els }, failed));
            }
            TNode::Form { .. } => out.push_str("<form>"),
            _ => out.push('?'),
        }
    }
    out
}

#[test]
fn a_button_becomes_classes() {
    let t = parse(r#"<button ui="button outlined small" type="submit">Go</button>"#);
    assert_eq!(
        render(&t.nodes, None),
        r#"<button type="submit" class="ui-button ui-button-outlined ui-button-sm">Go</button>"#
    );
    assert_eq!(t.ui.len(), 1);
    assert_eq!(t.ui[0].component, "button");
}

#[test]
fn author_classes_follow_the_component_classes() {
    let t = parse(r#"<a class="mt-2 w-full" ui="button text" href="/x">X</a>"#);
    assert_eq!(
        render(&t.nodes, None),
        r#"<a class="ui-button ui-button-text mt-2 w-full" href="/x">X</a>"#
    );
    assert_eq!(t.classes.len(), 2);
    assert_eq!(t.classes[0].0, "mt-2");
}

#[test]
fn a_field_is_marked_invalid_and_described_by_its_message() {
    let src = r#"<form lingot-action="register"><label ui="label">Email <input ui="input" type="email" name="email"></label><small ui="error">Bad address</small><button ui="button">Ok</button></form>"#;
    let t = parse(src);
    let ok = render(&t.nodes, None);
    assert!(
        ok.contains(r#"<input type="email" name="email" class="ui-inputtext">"#),
        "{ok}"
    );
    assert!(!ok.contains("Bad address"), "{ok}");
    let failed = render(&t.nodes, Some("email"));
    assert!(
        failed.contains(r#"<input type="email" name="email" class="ui-inputtext ui-invalid" aria-invalid="true" aria-describedby="register-email-error">"#),
        "{failed}"
    );
    assert!(
        failed.contains(r#"<small class="ui-error" id="register-email-error">Bad address</small>"#),
        "{failed}"
    );
}

#[test]
fn a_field_without_message_is_not_described() {
    let t = parse(r#"<form lingot-action="a"><label>Name <input ui="input" name="name"></label></form>"#);
    let failed = render(&t.nodes, Some("name"));
    assert!(failed.contains(r#"aria-invalid="true">"#), "{failed}");
    assert!(!failed.contains("aria-describedby"), "{failed}");
}

#[test]
fn a_switch_gets_its_role() {
    let t = parse(r#"<label ui="label"><input type="checkbox" ui="switch" name="on"> On</label>"#);
    assert!(
        render(&t.nodes, None).contains(r#"<input type="checkbox" name="on" class="ui-toggleswitch" role="switch">"#)
    );
}

#[test]
fn a_field_needs_a_label() {
    let (code, msg, _) = err(r#"<input ui="input" name="q">"#);
    assert_eq!((code.as_str(), msg.as_str()), ("E0518", "form field has no label"));
    parse(r#"<label for="q">Search</label><input ui="input" id="q" name="q">"#);
    parse(r#"<input ui="input" aria-label="Search" name="q">"#);
}

#[test]
fn errors_of_the_ui_attribute() {
    let (code, msg, fix) = err(r#"<button ui="button outline">x</button>"#);
    assert_eq!(code, "E0517");
    assert_eq!(msg, "unknown option `outline` for component `button`");
    assert!(fix.starts_with("did you mean `outlined`?"));
    let (code, msg, _) = err(r#"<button ui="{{x}}">x</button>"#);
    assert_eq!(
        (code.as_str(), msg.as_str()),
        ("E0517", "the `ui` attribute must be literal")
    );
    let (code, _, _) = err(r#"<div ui="input"></div>"#);
    assert_eq!(code, "E0517");
    let (code, msg, _) = err(r#"<form lingot-action="a"><small ui="error">x</small></form>"#);
    assert_eq!(code, "E0518");
    assert_eq!(msg, "`ui=\"error\"` follows no field of a `lingot-action` form");
    let (code, _, _) = err(r#"<label>x <input ui="input" name="n" aria-invalid="false"></label>"#);
    assert_eq!(code, "E0517");
    let (code, _, _) = err(
        r#"<form lingot-action="a"><label>x <input ui="input" name="n"></label>{{#if x}}<small ui="error">x{{/if}}</small></form>"#,
    );
    assert_eq!(code, "E0518");
}

#[test]
fn classes_and_seo_facts_are_recorded() {
    let t = parse(
        r#"<html lang="fr"><head><title>T</title></head><body><h1 class="text-2xl {{x}}">H</h1><img src="/a.png" alt=""></body></html>"#,
    );
    assert!(t.seo.title && t.seo.h1 && t.seo.head_end);
    assert_eq!(t.seo.html.len(), 1);
    assert!(t.seo.html[0].0);
    assert_eq!(t.seo.images[0].0, vec!["width", "height"]);
    assert!(t.classes.is_empty());
    assert_eq!(t.dynamic_classes.len(), 1);
}

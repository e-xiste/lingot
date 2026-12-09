//! Rapport n° 47 (9 décembre 2026) : vérifications sur la page entière
//! (cibles des boutons, notification `sticky`, styles en ligne, liste
//! filtrée sous une inclusion dans une zone `lingot-live`, correction
//! proposée pour une classe `ui-*`).

use lingot_check::{SourceSet, check};
use lingot_syntax::Diagnostic;

const SOURCE: &str = "
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>T</title></head><body>{{> content}}</body></html>";

fn errors(ui: bool, home: &str, partial: Option<&str>) -> Vec<Diagnostic> {
    let mut toml = "name = \"t\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/t.redb\"\n".to_string();
    if ui {
        toml.push_str("[ui]\nprimary = \"indigo\"\n");
    }
    let mut templates = vec![
        ("base.html".to_string(), BASE.to_string()),
        ("login.html".to_string(), "<h1>Sign in</h1>".to_string()),
        ("home.html".to_string(), format!("<h1>Home</h1>{home}")),
    ];
    if let Some(p) = partial {
        templates.push(("_part.html".to_string(), p.to_string()));
    }
    let res = check(&SourceSet {
        toml: Some(toml),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates,
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
}

fn refused(ui: bool, home: &str, partial: Option<&str>, code: &str, says: &str) -> Diagnostic {
    let errs = errors(ui, home, partial);
    errs.iter()
        .find(|e| e.code == code && e.message.contains(says))
        .cloned()
        .unwrap_or_else(|| panic!("no {code} saying `{says}` in {errs:#?}"))
}

fn accepted(ui: bool, home: &str, partial: Option<&str>) {
    let errs = errors(ui, home, partial);
    assert!(errs.is_empty(), "{errs:#?}");
}

#[test]
fn m8_a_target_names_an_element_of_the_page() {
    refused(
        false,
        r#"<button commandfor="nope" command="show-modal">o</button>"#,
        None,
        "E0501",
        "names no element of page \"/\"",
    );
    refused(
        false,
        r#"<button popovertarget="nope">o</button>"#,
        None,
        "E0501",
        "names no element",
    );
    // L'élément d'une inclusion compte.
    accepted(
        false,
        r#"<button commandfor="d" command="show-modal">o</button>{{> part}}"#,
        Some(r#"<dialog id="d" aria-label="D"><p>x</p></dialog>"#),
    );
}

#[test]
fn m8_a_command_fits_its_target() {
    refused(
        true,
        r#"<button commandfor="m" command="show-modal">o</button><div ui="menu" id="m"><a href="/">a</a></div>"#,
        None,
        "E0501",
        "not a modal `<dialog>`",
    );
    refused(
        false,
        r#"<button commandfor="m" command="close">o</button><p id="m">x</p>"#,
        None,
        "E0501",
        "not a `<dialog>`",
    );
    refused(
        true,
        r#"<button commandfor="d" command="toggle-popover">o</button><dialog ui="dialog" id="d" aria-label="d"><p>x</p></dialog>"#,
        None,
        "E0501",
        "not a menu or a popover",
    );
    refused(
        false,
        r#"<button popovertarget="p">o</button><p id="p">x</p>"#,
        None,
        "E0501",
        "not a menu or a popover",
    );
    accepted(
        true,
        r#"<button popovertarget="m">o</button><div ui="menu" id="m"><a href="/">a</a></div>
<button commandfor="d" command="show-modal">o</button><dialog ui="dialog" id="d" aria-label="D"><button commandfor="d" command="close">c</button></dialog>
<button commandfor="p" command="toggle-popover">o</button><div id="p" popover>x</div>"#,
        None,
    );
}

#[test]
fn m9_a_sticky_toast_has_its_close_button() {
    refused(
        true,
        r#"<dialog ui="toast sticky" id="t"><p>x</p></dialog>"#,
        None,
        "E0517",
        "the `sticky` toast `t` has no close button",
    );
    accepted(
        true,
        r#"<dialog ui="toast sticky" id="t"><p>x</p><button commandfor="t" command="close">Close</button></dialog>"#,
        None,
    );
}

#[test]
fn b9_inline_styles_are_refused_in_a_ui_app() {
    refused(true, r#"<p style="color:red">x</p>"#, None, "E0501", "inline style");
    refused(true, r#"<style>p{color:red}</style>"#, None, "E0501", "inline style");
}

#[test]
fn m4_a_filtered_list_included_in_a_live_zone_is_refused() {
    let e = refused(
        true,
        r#"<div lingot-live>{{> part}}</div>"#,
        Some(r#"<label ui="label">Pick <select ui="select filter" name="a"><option>A</option></select></label>"#),
        "E0517",
        "is included inside a `lingot-live` zone",
    );
    assert!(e.file.ends_with("home.html"), "{e:?}");
    accepted(
        true,
        r#"<div lingot-live><p>x</p></div>{{> part}}"#,
        Some(r#"<label ui="label">Pick <select ui="select filter" name="a"><option>A</option></select></label>"#),
    );
}

#[test]
fn b8_a_ui_class_names_its_component() {
    let e = refused(
        true,
        r#"<div class="ui-combobox">x</div>"#,
        None,
        "E0519",
        "reserved for components",
    );
    assert!(e.fix.contains("`ui=\"select filter\"`"), "{}", e.fix);
    let e = refused(
        true,
        r#"<div class="ui-button-outlined">x</div>"#,
        None,
        "E0519",
        "reserved",
    );
    assert!(e.fix.contains("`ui=\"button outlined\"`"), "{}", e.fix);
    let e = refused(true, r#"<div class="ui-nothing">x</div>"#, None, "E0519", "reserved");
    assert!(
        e.fix.contains("`select`") && !e.fix.contains("ui=\"nothing\""),
        "{}",
        e.fix
    );
}

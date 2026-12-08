//! Rapport du testeur n° 46 (8 décembre 2026) : composants d'interface,
//! tranche 1. Un essai par défaut corrigé côté gabarits.

use lingot_syntax::parse_template;
use lingot_syntax::template::{TNode, Template};

fn parse(src: &str) -> Template {
    let (t, errs) = parse_template(0, "t.html", src);
    assert!(errs.is_empty(), "{src}\n{errs:?}");
    t
}

fn err(src: &str) -> (String, String, String) {
    let (_, errs) = parse_template(0, "t.html", src);
    let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
    (e.code.to_string(), e.message.clone(), e.fix.clone())
}

fn ifs(nodes: &[TNode], out: &mut Vec<bool>) {
    for n in nodes {
        match n {
            TNode::If {
                then, els, failed_form, ..
            } => {
                out.push(*failed_form);
                ifs(then, out);
                ifs(els, out);
            }
            TNode::Each { body, els, .. } => {
                ifs(body, out);
                ifs(els, out);
            }
            _ => {}
        }
    }
}

/// H1 : le champ `ui` et son message ne valent que dans le formulaire qui a
/// échoué ; le formulaire reçoit `_form` ; une condition de l'auteur reste
/// globale.
#[test]
fn h1_field_conditions_are_bound_to_the_failed_form() {
    let t = parse(
        r#"<form lingot-action="add_item"><label ui="label">New <input ui="input" name="title"></label><small ui="error">Bad</small></form>{{#each items.rows as it}}<form lingot-action="retitle"><input type="hidden" name="item_id" value="{{it.id}}"><label ui="label">Title <input ui="input" name="title"></label><small ui="error">Bad {{it.title}}</small></form>{{/each}}{{#if request.error_field == 'title'}}<p>x</p>{{/if}}<form lingot-action="plain"><input name="q"></form>"#,
    );
    let mut flags = Vec::new();
    ifs(&t.nodes, &mut flags);
    // Deux champs et deux messages liés au formulaire ; la condition écrite
    // par l'auteur ne l'est pas.
    assert_eq!(flags.iter().filter(|f| **f).count(), 4, "{flags:?}");
    assert_eq!(flags.iter().filter(|f| !**f).count(), 1, "{flags:?}");
    assert!(t.forms[0].keyed && t.forms[1].keyed);
    assert!(!t.forms[2].keyed, "a form without `ui` field gets no `_form`");
}

/// H2 : un champ fichier porte un composant et un message.
#[test]
fn h2_a_file_field_takes_an_error_message() {
    let t = parse(
        r#"<form lingot-action="publish"><label ui="label">Photo <input ui="file" type="file" name="photo"></label><small ui="error">Not an image.</small></form>"#,
    );
    assert_eq!(t.ui[1].component, "file");
    assert!(t.forms[0].fields[0].file);
    let (code, msg, fix) = err(
        r#"<form lingot-action="publish"><label>Photo <input type="file" name="photo"></label><small ui="error">Not an image.</small></form>"#,
    );
    assert_eq!(code, "E0518");
    assert_eq!(msg, "`ui=\"error\"` follows a `<input>` without a `ui` component");
    assert!(fix.contains("`file`"), "{fix}");
}

/// M2 : libellés et messages vides ou cachés.
#[test]
fn m2_empty_or_hidden_labels_and_messages_are_refused() {
    for src in [
        r#"<input ui="input" name="q" aria-label="">"#,
        r#"<input ui="input" name="q" aria-label="  ">"#,
        r#"<input ui="input" name="q" aria-labelledby="nowhere">"#,
        r#"<label for="t"></label><input ui="input" id="t" name="q">"#,
        r#"<label for="t"> <!-- c --> </label><input ui="input" id="t" name="q">"#,
        r#"<label ui="label"><input ui="input" name="q"></label>"#,
    ] {
        let (code, msg, _) = err(src);
        assert_eq!(
            (code.as_str(), msg.as_str()),
            ("E0518", "form field has no label"),
            "{src}"
        );
    }
    parse(r#"<h2 id="h">Search</h2><input ui="input" name="q" aria-labelledby="h">"#);
    parse(r#"<label for="t">{{t 'x'}}</label><input ui="input" id="t" name="q">"#);
    parse(r#"<input ui="input" name="q" aria-label="{{t 'x'}}">"#);
    let field = r#"<form lingot-action="a"><label>T <input ui="input" name="t"></label>"#;
    for msg in [
        r#"<small ui="error"></small>"#,
        r#"<small ui="error">  </small>"#,
        r#"<small ui="error"><span></span></small>"#,
        r#"<small ui="error"><!-- c --></small>"#,
    ] {
        let (code, m, _) = err(&format!("{field}{msg}</form>"));
        assert_eq!(
            (code.as_str(), m.as_str()),
            ("E0518", "an empty `ui=\"error\"` element"),
            "{msg}"
        );
    }
    for msg in [
        r#"<small ui="error" hidden>x</small>"#,
        r#"<small ui="error" aria-hidden="true">x</small>"#,
    ] {
        let (code, m, _) = err(&format!("{field}{msg}</form>"));
        assert_eq!(code, "E0518", "{msg}");
        assert!(m.contains("message with"), "{m}");
    }
    parse(&format!("{field}<small ui=\"error\">{{{{t 'e'}}}}</small></form>"));
    parse(&format!("{field}<small ui=\"error\"><b>Bad</b></small></form>"));
}

/// M3 : un message après un champ ordinaire ou un bouton ne se rattache
/// pas au champ `ui` d'avant.
#[test]
fn m3_a_message_after_a_plain_field_is_refused() {
    let (code, msg, _) = err(
        r#"<form lingot-action="a"><label>T<input ui="input" name="title"></label><label>N<input name="note"></label><small ui="error">x</small></form>"#,
    );
    assert_eq!(code, "E0518");
    assert!(msg.contains("`<input>` without a `ui` component"), "{msg}");
    let (code, _, _) = err(
        r#"<form lingot-action="a"><label>T<input ui="input" name="title"></label><button>Go</button><small ui="error">x</small></form>"#,
    );
    assert_eq!(code, "E0518");
    // Un champ caché entre les deux ne compte pas.
    parse(
        r#"<form lingot-action="a"><label>T<input ui="input" name="title"></label><input type="hidden" name="id" value="1"><small ui="error">x</small></form>"#,
    );
}

/// M4 : ce que les règles de référencement comptent.
#[test]
fn m4_seo_facts_are_read_strictly() {
    let h1 = |src: &str| parse(src).seo.h1;
    assert!(h1("<h1>x</h1>"));
    assert!(!h1("{{#if request.error}}<h1>x</h1>{{/if}}"));
    assert!(!h1("{{#each items.rows as it}}<h1>x</h1>{{/each}}"));
    assert!(!h1("<h1 hidden>x</h1>"));
    assert!(!h1("<template><h1>x</h1></template>"));
    assert!(!h1("<textarea><h1>x</h1></textarea>"));
    assert!(h1("<template></template><h1>x</h1>"));
    let title = |src: &str| parse(src).seo.title;
    assert!(title("<head><title>T</title></head>"));
    assert!(!title("<body><title>T</title></body>"));
    assert!(!title("<head>{{#if x}}<title>T</title>{{/if}}</head>"));
    let lang = |src: &str| parse(src).seo.html[0].0;
    assert!(lang(r#"<html lang="fr"></html>"#));
    assert!(!lang(r#"<html lang=""></html>"#));
    assert!(lang(r#"<html lang="{{request.lang}}"></html>"#));
    let img = |src: &str| parse(src).seo.images.first().map(|i| i.0.clone()).unwrap_or_default();
    assert!(img(r#"<img src="/a.png" alt="" width="40" height="30">"#).is_empty());
    assert!(img(r#"<img src="/a.png" alt="" width="{{w}}" height="30">"#).is_empty());
    assert_eq!(
        img(r#"<img src="/a.png" alt="" width="" height="abc">"#),
        vec!["width", "height"]
    );
    assert_eq!(
        img(r#"<img src="/a.png" alt width height="0">"#),
        vec!["width", "height"]
    );
    assert_eq!(
        img(r#"<form lingot-action="a"><input type="image" src="/go.png"></form>"#),
        vec!["alt"]
    );
}

/// B2 : deux `class`, ou un `class` sans valeur, sur un élément `ui`.
#[test]
fn b2_a_second_class_on_a_ui_element_is_refused() {
    let (code, msg, _) = err(r#"<button class="mt-2" ui="button" class="p-4">x</button>"#);
    assert_eq!(code, "E0517");
    assert!(msg.contains("two `class` attributes"), "{msg}");
    let (code, msg, _) = err(r#"<button ui="button" class>x</button>"#);
    assert_eq!(code, "E0517");
    assert!(msg.contains("without value"), "{msg}");
}

/// B3 : `</head>` lu dans le texte d'un `<title>` n'est pas la fin de
/// l'en-tête.
#[test]
fn b3_a_head_end_inside_a_title_does_not_count() {
    assert!(!parse("<head><title>M</head></title>").seo.head_end);
    assert!(parse("<head><title>M</head></title></head>").seo.head_end);
}

/// B4 : un caractère de contrôle est refusé, à sa position.
#[test]
fn b4_control_characters_are_refused() {
    let (_, errs) = parse_template(0, "t.html", "<p>a</p>\n<p>avant\u{1}milieu\u{1}apres</p>");
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].code, "E0501");
    assert_eq!((errs[0].line, errs[0].column), (2, 9));
    assert_eq!(errs[0].message, "control character U+0001 in a template");
    // Tabulation, sauts de ligne et saut de page restent admis.
    parse("<p>\ta\r\n\u{c}b</p>");
}

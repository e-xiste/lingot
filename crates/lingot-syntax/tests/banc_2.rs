//! Banc n° 2 (11 décembre 2026), à la lecture d'un gabarit : `{{else if}}`,
//! un attribut booléen posé par `{{#if c}}checked{{/if}}`, et le bouton
//! d'action `ui="form"` admis dans une zone `lingot-live`.

use lingot_syntax::parse_template;
use lingot_syntax::template::TNode;

fn errs(src: &str) -> Vec<lingot_syntax::Diagnostic> {
    parse_template(0, "t.html", src).1
}

fn refused(src: &str, code: &str, msg: &str) -> String {
    let e = errs(src);
    let e = e.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty());
    e.fix.clone()
}

/// La forme d'un arbre, sans les positions.
fn shape(nodes: &[TNode]) -> String {
    nodes
        .iter()
        .map(|n| match n {
            TNode::Text(t) => t.clone(),
            TNode::If { then, els, .. } => format!("[if {} | {}]", shape(then), shape(els)),
            TNode::Out { path, .. } => format!("{{{}}}", path.join(".")),
            _ => "?".to_string(),
        })
        .collect()
}

#[test]
fn else_if_is_an_if_alone_in_the_else_branch() {
    let short =
        "{{#if a.x}}<b>1</b>{{else if a.y == 'k'}}<b>2</b>{{else if a.z}}<b>3</b>{{else}}<b>4</b>{{/if}}<p>after</p>";
    let long = "{{#if a.x}}<b>1</b>{{else}}{{#if a.y == 'k'}}<b>2</b>{{else}}{{#if a.z}}<b>3</b>{{else}}<b>4</b>{{/if}}{{/if}}{{/if}}<p>after</p>";
    let (s, e) = parse_template(0, "t.html", short);
    assert!(e.is_empty(), "{e:?}");
    let (l, e) = parse_template(0, "t.html", long);
    assert!(e.is_empty(), "{e:?}");
    assert_eq!(shape(&s.nodes), shape(&l.nodes));
    assert_eq!(
        shape(&s.nodes),
        "[if <b>1</b> | [if <b>2</b> | [if <b>3</b> | <b>4</b>]]]<p>after</p>"
    );
    // Sans `{{else}}` final.
    let (t, e) = parse_template(0, "t.html", "{{#if a.x}}1{{else if a.y}}2{{/if}}");
    assert!(e.is_empty(), "{e:?}");
    assert_eq!(shape(&t.nodes), "[if 1 | [if 2 | ]]");
}

#[test]
fn else_if_refuses_what_it_cannot_mean() {
    let fix = refused(
        "{{#if a.x}}1{{else unless a.y}}2{{/if}}",
        "E0120",
        "unexpected `unless a.y` after `else`",
    );
    assert!(fix.contains("{{else if <condition>}}"), "{fix}");
    // La condition est celle d'un `{{#if}}`, avec les mêmes refus.
    refused(
        "{{#if a.x}}1{{else if (eq a.y 'k')}}2{{/if}}",
        "E0120",
        "helper call `(eq ...)` does not exist",
    );
    let fix = refused(
        "<ul>{{#each a.rows as r}}<li>{{r.n}}</li>{{else if a.x}}<li>none</li>{{/each}}</ul>",
        "E0501",
        "`{{else if ...}}` in an `{{#each}}`",
    );
    assert!(fix.contains("{{else}}{{#if ...}}"), "{fix}");
    // Un `{{else}}` après le dernier : un seul par test.
    assert!(!errs("{{#if a.x}}1{{else if a.y}}2{{else}}3{{else}}4{{/if}}").is_empty());
    assert!(!errs("{{#if a.x}}1{{else if a.y}}2").is_empty());
}

#[test]
fn a_boolean_attribute_is_set_by_an_if_inside_the_tag() {
    let (t, e) = parse_template(
        0,
        "t.html",
        r#"<input type="checkbox" name="done" aria-label="Done" {{#if row.done}}checked{{/if}}>"#,
    );
    assert!(e.is_empty(), "{e:?}");
    assert_eq!(
        shape(&t.nodes),
        r#"<input type="checkbox" name="done" aria-label="Done"[if  checked | ]>"#
    );
    for ok in [
        r#"<select name="l" aria-label="L"><option value="a" {{#if p.l == 'a'}}selected{{/if}}>A</option></select>"#,
        r#"<button {{#if not row.open}}disabled{{/if}}>Go</button>"#,
        r#"<input name="t" aria-label="T" {{#if row.must}}required{{/if}} {{#if row.fixed}}readonly{{/if}}>"#,
        r#"<textarea name="t" aria-label="T" {{ #if row.fixed }} readonly {{ /if }}></textarea>"#,
    ] {
        assert!(errs(ok).is_empty(), "{ok}: {:?}", errs(ok));
    }
}

#[test]
fn nothing_else_enters_a_tag() {
    let around = |attr: &str| format!(r#"<input name="t" aria-label="T" {{{{#if row.x}}}}{attr}{{{{/if}}}}>"#);
    // Ni attribut à valeur, ni nom hors de la liste, ni deux attributs.
    let fix = refused(
        &around(r#"value="1""#),
        "E0501",
        "`{{#if}}` inside a tag around `value`, which is not a boolean attribute it can set",
    );
    assert!(fix.contains("{{#if <condition>}}checked{{/if}}"), "{fix}");
    refused(
        &around("hidden"),
        "E0501",
        "`{{#if}}` inside a tag around `hidden`, which is not a boolean attribute it can set",
    );
    refused(
        &around("onclick"),
        "E0501",
        "`{{#if}}` inside a tag around `onclick`, which is not a boolean attribute it can set",
    );
    refused(
        &around("checked required"),
        "E0501",
        "`{{#if}}` inside a tag does not hold one boolean attribute alone",
    );
    refused(
        &around("checked{{else}}required"),
        "E0501",
        "`{{#if}}` inside a tag does not hold one boolean attribute alone",
    );
    refused(
        &around("{{row.attr}}"),
        "E0501",
        "`{{#if}}` inside a tag does not hold one boolean attribute alone",
    );
    // Sur l'élément qui le porte.
    let fix = refused(
        r#"<div {{#if row.x}}checked{{/if}}>x</div>"#,
        "E0501",
        "`checked` on `<div>`",
    );
    assert!(fix.contains("`<input>`"), "{fix}");
    // Une fois.
    refused(
        r#"<input type="checkbox" name="t" aria-label="T" checked {{#if row.x}}checked{{/if}}>"#,
        "E0501",
        "attribute `checked` is written twice",
    );
    refused(
        r#"<input type="checkbox" name="t" aria-label="T" {{#if row.x}}checked{{/if}} checked>"#,
        "E0501",
        "attribute `checked` is written twice",
    );
    // Une sortie dans une balise reste refusée, et dit la voie.
    let fix = refused(
        r#"<input name="t" aria-label="T" {{row.attrs}}>"#,
        "E0501",
        "interpolation inside a tag, outside a quoted attribute value",
    );
    assert!(fix.contains("{{#if <condition>}}checked{{/if}}"), "{fix}");
}

const LIKE: &str = r#"<form ui="form" lingot-action="like"><input type="hidden" name="id" value="{{p.id}}"><button ui="button">Like</button></form>"#;
const TEXTS: &str = r#" data-form-offline="Offline." data-form-failed="Failed." data-form-expired="Expired.""#;

#[test]
fn an_action_button_lives_in_a_live_zone_without_texts() {
    // Champs cachés et boutons : admis dans une zone, sans texte ; hors
    // d'une zone aussi.
    let zone = format!("<ul lingot-live>{{{{#each a.rows as p}}}}<li>{LIKE}</li>{{{{/each}}}}</ul>");
    let (t, e) = parse_template(0, "t.html", &zone);
    assert!(e.is_empty(), "{e:?}");
    assert!(t.forms[0].enhanced && !t.forms[0].typed);
    assert!(errs(LIKE).is_empty());
    // Ses textes, s'il les porte, ne sont pas vides.
    refused(
        &LIKE.replace(r#"lingot-action="like""#, r#"lingot-action="like" data-form-failed="""#),
        "E0518",
        "`data-form-failed` is empty",
    );
    // Un champ à remplir : hors de la zone, et avec ses textes.
    let typed = |attrs: &str| {
        format!(
            r#"<form ui="form" lingot-action="add"{attrs}><label ui="label">Text <input ui="input" name="body"></label><button ui="button">Add</button></form>"#
        )
    };
    let fix = refused(
        &format!("<div lingot-live>{}</div>", typed(TEXTS)),
        "E0517",
        "a `ui=\"form\"` inside a `lingot-live` zone has a field to fill",
    );
    assert!(fix.contains("hidden fields and buttons"), "{fix}");
    let fix = refused(
        &typed(""),
        "E0518",
        "a `<form ui=\"form\">` without `data-form-offline`",
    );
    assert!(fix.contains("nothing to fill"), "{fix}");
    let (t, e) = parse_template(0, "t.html", &typed(TEXTS));
    assert!(e.is_empty(), "{e:?}");
    assert!(t.forms[0].typed);
    // Une case à cocher, une liste : des champs à remplir.
    for field in [
        r#"<input ui="checkbox" type="checkbox" name="done" aria-label="Done">"#,
        r#"<select ui="select" name="k" aria-label="K"><option>a</option></select>"#,
    ] {
        let src = format!(
            r#"<div lingot-live><form ui="form" lingot-action="set"{TEXTS}>{field}<button ui="button">Set</button></form></div>"#
        );
        refused(
            &src,
            "E0517",
            "a `ui=\"form\"` inside a `lingot-live` zone has a field to fill",
        );
    }
}

#[test]
fn two_fields_in_one_label_name_the_conditional_attribute() {
    let e = errs(
        r#"<form lingot-action="set"><label ui="label">{{#if s.on}}<input ui="switch" type="checkbox" name="on" checked>{{else}}<input ui="switch" type="checkbox" name="on">{{/if}} On</label><button>Save</button></form>"#,
    );
    let e = e.iter().find(|e| e.code == "E0518").unwrap_or_else(|| panic!("{e:?}"));
    assert_eq!(e.message, "a second field inside the same `<label>`");
    assert!(e.fix.contains("{{#if row.done}}checked{{/if}}"), "{}", e.fix);
    // Écrit une fois : admis.
    let once = r#"<form lingot-action="set"><label ui="label"><input ui="switch" type="checkbox" name="on" {{#if s.on}}checked{{/if}}> On</label><button>Save</button></form>"#;
    assert!(errs(once).is_empty(), "{:?}", errs(once));
}

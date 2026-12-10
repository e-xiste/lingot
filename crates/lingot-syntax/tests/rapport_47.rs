//! Rapport n° 47 (9 décembre 2026) : composants d'interface, tranche 2.
//! Un test par défaut corrigé dans l'analyse des gabarits.

use lingot_syntax::parse_template;
use lingot_syntax::template::{TNode, Template};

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

fn refused(src: &str, code: &str, msg: &str) {
    let (c, m, f) = err(src);
    assert_eq!((c.as_str(), m.as_str()), (code, msg), "{src}");
    assert!(!f.is_empty());
}

#[test]
fn m4_a_filtered_list_is_refused_in_a_live_zone() {
    refused(
        r#"<div lingot-live><label ui="label">Pick <select ui="select filter" name="a"><option>A</option></select></label></div>"#,
        "E0517",
        "a filtered list inside a `lingot-live` zone",
    );
    // Hors de la zone : admise, et relevée pour les inclusions.
    let t = parse(r#"<label ui="label">Pick <select ui="select filter" name="a"><option>A</option></select></label>"#);
    assert_eq!(t.filters.len(), 1);
}

#[test]
fn b1_a_filtered_list_chooses_one_value() {
    for attr in ["multiple", "size=\"5\""] {
        refused(
            &format!(
                r#"<label ui="label">P <select ui="select filter" name="a" {attr}><option>A</option></select></label>"#
            ),
            "E0517",
            "`select filter` on a `<select>` with `multiple` or `size`",
        );
    }
}

#[test]
fn m6_a_tooltip_is_a_direct_child_of_its_button() {
    refused(
        r#"<button><b><span ui="tooltip">x</span></b></button>"#,
        "E0517",
        "a tooltip that is not a direct child of its `<button>` or `<a>`",
    );
    refused(
        r#"<button>y<span ui="tooltip">x<span ui="tooltip">z</span></span></button>"#,
        "E0517",
        "a tooltip that is not a direct child of its `<button>` or `<a>`",
    );
    refused(
        r#"<p><span ui="tooltip">x</span></p>"#,
        "E0517",
        "a tooltip outside a `<button>` or `<a>`",
    );
    // Après une icône (`<svg>` fermé) ou du texte en gras refermé : admise.
    parse(r#"<button><svg ui="icon trash"></svg><b>Delete</b><span ui="tooltip">Delete it</span></button>"#);
}

#[test]
fn m7_tabs_are_details_of_one_name_one_open() {
    refused(
        r#"<div ui="tabs"></div>"#,
        "E0517",
        "a `<div ui=\"tabs\">` without `<details>`",
    );
    refused(
        r#"<div ui="tabs"><p>x</p></div>"#,
        "E0517",
        "`<p>` in a `<div ui=\"tabs\">`",
    );
    refused(
        r#"<div ui="tabs"><details open><summary>a</summary></details></div>"#,
        "E0517",
        "a tab `<details>` without `name`",
    );
    refused(
        r#"<div ui="tabs"><details name="a" open><summary>a</summary></details><details name="b"><summary>b</summary></details></div>"#,
        "E0517",
        "tabs with two names, `a` and `b`",
    );
    refused(
        r#"<div ui="tabs"><details name="a"><summary>a</summary></details></div>"#,
        "E0517",
        "no tab is open",
    );
    refused(
        r#"<div ui="tabs"><details name="a" open><summary>a</summary></details><details name="a" open><summary>b</summary></details></div>"#,
        "E0517",
        "two tabs are open",
    );
    refused(
        r#"<div ui="tabs">loose<details name="a" open><summary>a</summary></details></div>"#,
        "E0517",
        "text directly inside `ui=\"tabs\"`",
    );
    let many: String = (0..17)
        .map(|k| {
            format!(
                r#"<details name="a"{}><summary>{k}</summary></details>"#,
                if k == 0 { " open" } else { "" }
            )
        })
        .collect();
    refused(&format!(r#"<div ui="tabs">{many}</div>"#), "E0517", "more than 16 tabs");
    // Onglets entre pages : un nom, des liens, la page courante.
    refused(
        r#"<nav ui="tabs"><a href="/" aria-current="page">a</a></nav>"#,
        "E0518",
        "a `<nav ui=\"tabs\">` has no name",
    );
    // Banc n° 1 (10 décembre 2026), changement délibéré de règle : sans
    // `aria-current` écrit, Lingot marque lui-même le lien de la page
    // (un `href` interpolé ne pouvait pas le porter) ; c'était E0517.
    parse(r#"<nav ui="tabs" aria-label="S"><a href="/">a</a></nav>"#);
    refused(
        r#"<nav ui="tabs" aria-label="S"><span>a</span></nav>"#,
        "E0517",
        "`<span>` in a `<nav ui=\"tabs\">`",
    );
    // Admis : panneaux riches, blocs dans un panneau.
    parse(
        r#"<div ui="tabs"><details name="t" open><summary>A</summary><div><p>1</p>{{#if x}}<p>2</p>{{/if}}</div></details>
<details name="t"><summary>B</summary><p>3</p></details></div>"#,
    );
    parse(r#"<nav ui="tabs" aria-label="S"><a href="/" aria-current="page">a</a><a href="/b">b</a></nav>"#);
}

#[test]
fn b15_a_details_starts_with_its_summary() {
    refused(
        r#"<details ui="accordion"><p>x</p></details>"#,
        "E0517",
        "a `<details>` whose first element is `<p>`, not `<summary>`",
    );
    refused(
        r#"<details ui="accordion">x</details>"#,
        "E0517",
        "a `<details>` without `<summary>`",
    );
    refused(
        r#"<dialog ui="dialog" id="d" aria-label="d" open><p>x</p></dialog>"#,
        "E0517",
        "`open` on a `ui=\"dialog\"` element: Lingot sets it",
    );
}

#[test]
fn m8_targets_are_literal_and_lingot_sets_the_fallback() {
    refused(
        r#"<button commandfor="{{p.id}}" command="show-modal">o</button>"#,
        "E0501",
        "`commandfor` holds an interpolation",
    );
    refused(
        r#"<button popovertarget="m-{{p.id}}">o</button>"#,
        "E0501",
        "`popovertarget` holds an interpolation",
    );
    refused(
        r#"<dialog ui="dialog" id="{{p.id}}" aria-label="d"><p>x</p></dialog>"#,
        "E0517",
        "a `ui=\"dialog\"` element has no literal `id`",
    );
    refused(
        r#"<button commandfor="d" command="close" popovertargetaction="show">o</button>"#,
        "E0501",
        "`popovertargetaction` on a button with a command: Lingot sets it",
    );
    refused(
        r#"<button commandfor="d" commandfor="d" command="show-modal">o</button>"#,
        "E0501",
        "attribute `commandfor` is written twice",
    );
    for comp in [r#"div ui="menu" id="m""#, r#"div ui="popover" id="m""#] {
        refused(
            &format!(r#"<{comp} popover="manual"><a href="/">a</a></div>"#),
            "E0517",
            &format!(
                "`popover` on a `ui=\"{}\"` element: Lingot sets it",
                if comp.contains("menu") { "menu" } else { "popover" }
            ),
        );
    }
    // Les cibles et les `id` partent vers la vérification de la page.
    let t = parse(
        r#"<button commandfor="d" command="show-modal">o</button><button popovertarget="m">m</button>
<dialog ui="dialog" id="d" aria-label="D"><p>x</p></dialog><div ui="menu" id="m"><a href="/">a</a></div><p id="x" popover>p</p>"#,
    );
    let targets: Vec<(&str, Option<&str>)> = t.targets.iter().map(|x| (x.id.as_str(), x.command)).collect();
    assert_eq!(targets, vec![("d", Some("show-modal")), ("m", None)]);
    let ids: Vec<(&str, &str, bool)> = t
        .ids
        .iter()
        .map(|i| (i.id.as_str(), i.element.as_str(), i.popover))
        .collect();
    assert_eq!(ids, vec![("d", "dialog", true), ("m", "div", true), ("x", "p", true)]);
}

#[test]
fn m9_a_sticky_toast_is_a_dialog_that_closes() {
    refused(
        r#"<div ui="toast sticky"><p>x</p></div>"#,
        "E0517",
        "a `sticky` toast that cannot be closed",
    );
    let t = parse(
        r#"<dialog ui="toast sticky" id="t"><p>x</p><button commandfor="t" command="close">Close</button></dialog>"#,
    );
    assert!(t.ids.iter().any(|i| i.id == "t" && i.sticky));
    let h = text(&t);
    assert!(
        h.contains(r#"class="ui-toast ui-toast-info ui-toast-sticky ui-toast-bottom-right" open="" role="status""#),
        "{h}"
    );
}

#[test]
fn b6_hidden_or_conditional_text_does_not_name_a_button() {
    for inner in [
        r#"<span class="hidden">Home</span>"#,
        r#"<span aria-hidden="true">Home</span>"#,
        r#"{{#if request.error}}Home{{/if}}"#,
        r#"{{#each p.tags as t}}{{t.name}}{{/each}}"#,
    ] {
        refused(
            &format!(r#"<button ui="button"><svg ui="icon home"></svg>{inner}</button>"#),
            "E0518",
            "a `<button>` that holds only an icon has no name",
        );
    }
    // Les deux branches nomment : admis ; un texte `sr-only` aussi.
    parse(r#"<button>{{#if request.error}}Retry{{else}}Send{{/if}}<svg ui="icon home"></svg></button>"#);
    // Caché sur un téléphone, montré au-delà : le texte compte et le bouton
    // garde sa largeur (régression vue sur la navigation de Fil).
    let h = text(&parse(
        r#"<a ui="button text" href="/"><svg ui="icon home"></svg><span class="hidden sm:inline">Home</span><span class="sr-only sm:hidden">Home</span></a>"#,
    ));
    assert!(!h.contains("ui-button-icon-only"), "{h}");
    refused(
        r#"<a ui="button text" href="/"><svg ui="icon home"></svg><span class="hidden">Home</span></a>"#,
        "E0518",
        "a `<a>` that holds only an icon has no name",
    );
    refused(
        r#"<details ui="accordion"><summary><svg ui="icon home"></svg></summary><p>x</p></details>"#,
        "E0518",
        "a `<summary>` that holds only an icon has no name",
    );
    refused(
        r#"<button aria-labelledby="zz"><svg ui="icon home"></svg></button>"#,
        "E0518",
        "`aria-labelledby` names no element of the template",
    );
    refused(
        r#"<dialog ui="dialog" id="d" aria-labelledby="zz"><p>x</p></dialog>"#,
        "E0518",
        "`aria-labelledby` names no element of the template",
    );
}

fn text(t: &Template) -> String {
    let mut out = String::new();
    fn walk(nodes: &[TNode], out: &mut String) {
        for n in nodes {
            match n {
                TNode::Text(s) => out.push_str(s),
                TNode::Out { path, .. } => out.push_str(&format!("{{{{{}}}}}", path.join("."))),
                TNode::If { then, els, .. } => {
                    out.push_str("{{#if}}");
                    walk(then, out);
                    out.push_str("{{else}}");
                    walk(els, out);
                    out.push_str("{{/if}}");
                }
                _ => out.push('?'),
            }
        }
    }
    walk(&t.nodes, &mut out);
    out
}

#[test]
fn b6_an_icon_named_by_empty_data_is_decorative() {
    let h = text(&parse(r#"<svg ui="icon bell" aria-label="{{me.unread}}"></svg>"#));
    // Vide : décorative ; sinon : une image nommée.
    let (then, els) = h.split_once("{{else}}").unwrap();
    assert!(
        then.contains(r#" aria-hidden="true""#) && !then.contains("role=\"img\""),
        "{h}"
    );
    assert!(els.contains(r#" role="img""#) && !els.contains("aria-hidden"), "{h}");
    assert!(h.ends_with("{{/if}}</svg>"), "{h}");
    // Écrite fermée : même chose, sans ` /` laissé dans la balise.
    let h = text(&parse(r#"<svg ui="icon bell" aria-label="{{me.unread}}" />"#));
    assert!(!h.contains(" /"), "{h}");
}

#[test]
fn b7_the_role_of_a_component_is_lingots() {
    refused(
        r#"<div ui="toast error" role="status"><p>x</p></div>"#,
        "E0517",
        "`role` on a `ui=\"toast\"` element: Lingot sets it",
    );
    refused(
        r#"<label ui="label"><input ui="switch" type="checkbox" role="checkbox" name="a"> x</label>"#,
        "E0517",
        "`role` on a `ui=\"switch\"` element: Lingot sets it",
    );
    refused(
        r#"<div ui="message" role="presentation">x</div>"#,
        "E0517",
        "`role` on a `ui=\"message\"` element: Lingot sets it",
    );
    refused(
        r#"<div ui="toast" aria-live="off"><p>x</p></div>"#,
        "E0517",
        "`aria-live` on a `ui=\"toast\"` element: Lingot sets it",
    );
}

#[test]
fn b8_the_proposed_fixes_are_right() {
    let (_, _, fix) = err(r#"<select ui="autocomplete" name="a"><option>A</option></select>"#);
    assert!(fix.starts_with("did you mean `select filter`?"), "{fix}");
    refused(
        r#"<button commandfor="d" command="{{p.kind}}">o</button>"#,
        "E0501",
        "a command cannot be interpolated",
    );
    refused(
        r#"<h1>x</h1><svg ui="icon home"></svg"#,
        "E0120",
        "tag `</svg` is never closed",
    );
}

#[test]
fn b9_inline_styles_are_recorded() {
    let t = parse(r#"<p style="color:red">x</p><style>p{}</style>"#);
    assert_eq!(t.styles.len(), 2);
}

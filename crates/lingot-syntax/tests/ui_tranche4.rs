//! Composants d'interface, tranche 4 (9 décembre 2026) : nom du bouton du
//! calendrier fourni par l'application, lien vers la page précédente.

use lingot_syntax::parse_template;

fn errs(src: &str) -> Vec<lingot_syntax::Diagnostic> {
    parse_template(0, "t.html", src).1
}

fn refused(src: &str, code: &str, msg: &str) {
    let e = errs(src);
    let e = e.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty());
}

#[test]
fn the_calendar_button_is_named_by_the_application() {
    let cal = |attrs: &str| {
        format!(r#"<label ui="label">Arrival <input ui="input calendar" type="date" name="d"{attrs}></label>"#)
    };
    for ok in [
        r#" data-calendar-label="Choose the arrival date""#,
        r#" data-calendar-label="{{t 'booking.pick'}}""#,
        r#" data-calendar-label="{{params.hint}}""#,
    ] {
        assert!(errs(&cal(ok)).is_empty(), "{ok}: {:?}", errs(&cal(ok)));
    }
    refused(&cal(""), "E0518", "the button of a calendar has no name");
    for empty in [
        r#" data-calendar-label="""#,
        r#" data-calendar-label="  ""#,
        " data-calendar-label",
    ] {
        refused(&cal(empty), "E0518", "`data-calendar-label` is empty");
    }
    // La correction montre l'attribut à écrire.
    let e = errs(&cal(""));
    assert!(
        e[0].fix.contains("data-calendar-label=\"Choose the arrival date\""),
        "{}",
        e[0].fix
    );
    // Un champ de date sans calendrier n'en a pas besoin.
    assert!(errs(r#"<label ui="label">Day <input ui="input" type="date" name="d"></label>"#).is_empty());
}

fn pager(links: &str) -> String {
    format!(
        r#"<ul>{{{{#each rows.rows as r}}}}<li>x</li>{{{{/each}}}}</ul><nav ui="paginator rows" aria-label="Pages">{links}</nav>"#
    )
}

#[test]
fn a_paginator_may_link_to_the_previous_page() {
    let (t, e) = parse_template(
        0,
        "t.html",
        &pager(r#"<a rel="first">First</a><a rel="prev">Previous</a><a rel="next">Next</a>"#),
    );
    assert!(e.is_empty(), "{e:?}");
    assert_eq!(t.lists.len(), 1);
    // Sans `rel="first"` ni `rel="prev"` : admis ; `next` reste exigé.
    assert!(errs(&pager(r#"<a rel="prev">Previous</a><a rel="next">Next</a>"#)).is_empty());
    refused(
        &pager(r#"<a rel="prev">Previous</a>"#),
        "E0517",
        "a paginator without `<a rel=\"next\">`",
    );
    refused(
        &pager(r#"<a rel="prev">P</a><a rel="prev">Q</a><a rel="next">N</a>"#),
        "E0517",
        "two `<a rel=\"prev\">` in a paginator",
    );
    refused(
        &pager(r#"<a rel="previous">P</a><a rel="next">N</a>"#),
        "E0517",
        "`rel=\"previous\"` on a link of a paginator",
    );
    refused(
        &pager(r#"<a rel="prev" href="/x">P</a><a rel="next">N</a>"#),
        "E0517",
        "`href` on a link of a paginator: Lingot sets it",
    );
    refused(
        &pager(r#"{{#if x}}<a rel="prev">P</a>{{/if}}<a rel="next">N</a>"#),
        "E0517",
        "a link of a paginator inside `{{#if}}` or `{{#each}}`",
    );
    refused(
        &pager(r#"<a rel="prev"></a><a rel="next">N</a>"#),
        "E0518",
        "a link of a paginator has no text",
    );
}

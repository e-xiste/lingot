//! Rapport n° 49 (9 décembre 2026) : inclusions dans un composant à règles
//! de structure (M5), noms vides par entité ou élément invisible (B1),
//! contenu interactif (B2), squelette non vide (B3), dates littérales et
//! second champ d'un `<label>` (B4).

use lingot_syntax::parse_template;
use lingot_syntax::template::{blank_text, html_date};

fn ok(src: &str) {
    let (_, errs) = parse_template(0, "t.html", src);
    assert!(errs.is_empty(), "{src}: {errs:?}");
}

fn refused(src: &str, code: &str, msg: &str) -> String {
    let (_, errs) = parse_template(0, "t.html", src);
    let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty());
    e.fix.clone()
}

fn table(header: &str) -> String {
    format!(
        r#"<table ui="datatable"><thead><tr><th ui="sort title">{header}</th></tr></thead><tbody>{{{{#each rows.rows as r}}}}<tr><td>x</td></tr>{{{{/each}}}}</tbody></table>"#
    )
}

fn pager(links: &str) -> String {
    format!(r#"{}<nav ui="paginator rows" aria-label="P">{links}</nav>"#, table("T"))
}

#[test]
fn rapport_49_m5_no_inclusion_inside_a_component_judged_by_its_structure() {
    for (src, comp) in [
        (
            r#"<ol ui="steps"><li>A</li>{{#if params.x}}{{> part}}{{/if}}<li aria-current="step">C</li></ol>"#,
            "steps",
        ),
        (
            r#"<nav ui="sidenav" aria-label="S"><a href="/" aria-current="page">A</a>{{> part}}</nav>"#,
            "sidenav",
        ),
        (
            r#"<nav ui="breadcrumb" aria-label="B"><ol><li><a href="/">H</a></li><li aria-current="page">X</li>{{> part}}</ol></nav>"#,
            "breadcrumb",
        ),
        (r#"<div ui="skeleton">{{> part}}</div>"#, "skeleton"),
        (
            r#"<div ui="tabs"><details name="t" open><summary>A</summary>x</details>{{> part}}</div>"#,
            "tabs",
        ),
    ] {
        let fix = refused(
            src,
            "E0517",
            &format!("inclusion `{{{{> part}}}}` inside `ui=\"{comp}\"`"),
        );
        assert!(fix.contains("_part.html"), "{fix}");
    }
    refused(
        &pager(r#"<a rel="next">N</a>{{> part}}"#),
        "E0517",
        "inclusion `{{> part}}` inside `ui=\"paginator\"`",
    );
    refused(
        &table("{{> part}}"),
        "E0517",
        "inclusion `{{> part}}` inside `ui=\"sort\"`",
    );
    // Le composant entier dans une inclusion, ou une inclusion dans un
    // panneau d'onglets, restent admis.
    ok(r#"<div>{{> steps}}</div>"#);
    ok(r#"<div ui="tabs"><details name="t" open><summary>A</summary>{{> panel}}</details></div>"#);
    ok(r#"<ol ui="steps"><li>A</li><li aria-current="step">B</li></ol>{{> part}}"#);
}

#[test]
fn rapport_49_b1_an_invisible_character_names_nothing() {
    for blank in [
        "&nbsp;", "&#x200B;", "&zwnj;", "&#32;", "\u{200B}", "\u{a0}", " &nbsp; ",
    ] {
        assert!(blank_text(blank), "{blank:?}");
        refused(
            &format!(r#"<nav ui="paginator rows" aria-label="{blank}"><a rel="next">N</a></nav>"#),
            "E0518",
            "a `<nav ui=\"paginator\">` has no name",
        );
        refused(
            &format!(r#"<nav ui="breadcrumb" aria-label="{blank}"><ol><li aria-current="page">X</li></ol></nav>"#),
            "E0518",
            "a `<nav ui=\"breadcrumb\">` has no name",
        );
        refused(
            &format!(r#"<progress ui="progress" aria-label="{blank}" value="1" max="2"></progress>"#),
            "E0518",
            "progress bar has no label",
        );
        refused(
            &pager(&format!("<a rel=\"next\">{blank}</a>")),
            "E0518",
            "a link of a paginator has no text",
        );
        refused(&table(blank), "E0518", "the sortable header `title` has no text");
    }
    for shown in ["A", "&eacute;", "&#65;", "x&nbsp;y"] {
        assert!(!blank_text(shown), "{shown:?}");
    }
    // Un texte caché ne nomme pas le lien de tri.
    for hidden in [r#"<span aria-hidden="true">T</span>"#, "<span hidden>T</span>"] {
        refused(&table(hidden), "E0518", "the sortable header `title` has no text");
    }
    ok(&table(r#"Title <span aria-hidden="true">*</span>"#));
    ok(&table(r#"<span class="sr-only">Title</span>"#));
    // `aria-labelledby` vers un élément vide.
    for target in [
        r#"<span id="e"></span>"#,
        r#"<span id="e"> </span>"#,
        r#"<span id="e">&nbsp;</span>"#,
    ] {
        refused(
            &format!(r#"{target}<nav ui="paginator rows" aria-labelledby="e"><a rel="next">N</a></nav>"#),
            "E0518",
            "`aria-labelledby` names `e`, an element without text",
        );
        refused(
            &format!(r#"{target}<input ui="input" name="q" aria-labelledby="e">"#),
            "E0518",
            "form field has no label",
        );
    }
    ok(r#"<h2 id="e">Pages</h2><nav ui="paginator rows" aria-labelledby="e"><a rel="next">N</a></nav>"#);
    ok(r#"<h2 id="e"><span>Pages</span></h2><input ui="input" name="q" aria-labelledby="e">"#);
    ok(r#"<span id="e">{{params.title}}</span><input ui="input" name="q" aria-labelledby="e">"#);
}

#[test]
fn rapport_49_b2_nothing_focusable_in_a_sortable_header_or_a_paginator() {
    for inner in [
        r#"<span tabindex="0">T</span>"#,
        r#"<span tabindex="-1">T</span>"#,
        r#"<span contenteditable>T</span>"#,
        r#"<span role="button">T</span>"#,
        r#"<span role="link">T</span>"#,
        "<iframe></iframe>",
        "<object></object>",
        "<embed>",
        "<audio controls></audio>",
        "<video controls></video>",
    ] {
        let (_, errs) = parse_template(0, "t.html", &table(&format!("T {inner}")));
        let e = errs.first().unwrap_or_else(|| panic!("no error for {inner}"));
        assert_eq!(e.code, "E0517", "{inner}");
        assert!(
            e.message.ends_with("inside a sortable header"),
            "{inner}: {}",
            e.message
        );
    }
    refused(
        &table(r#"T <span tabindex="0">x</span>"#),
        "E0517",
        "a `<span>` with `tabindex` inside a sortable header",
    );
    for inner in [r#"<span tabindex="0">x</span>"#, r#"<span role="button">x</span>"#] {
        let (_, errs) = parse_template(0, "t.html", &pager(&format!(r#"<a rel="next">N</a>{inner}"#)));
        let e = errs.first().unwrap_or_else(|| panic!("no error for {inner}"));
        assert_eq!(e.code, "E0517", "{inner}");
        assert!(e.message.ends_with("in a paginator"), "{inner}: {}", e.message);
    }
    for attr in ["hidden", r#"aria-hidden="true""#] {
        refused(
            &pager(&format!(r#"<a rel="next" {attr}>N</a>"#)),
            "E0517",
            "a link of a paginator with `hidden` or `aria-hidden`",
        );
    }
}

#[test]
fn rapport_49_b3_a_skeleton_is_empty_and_takes_no_focus() {
    refused(r#"<div ui="skeleton">text</div>"#, "E0517", "text inside a skeleton");
    refused(
        r#"<div ui="skeleton">{{params.x}}</div>"#,
        "E0517",
        "text inside a skeleton",
    );
    for attr in [r#"tabindex="0""#, r#"role="button""#, r#"aria-label="Loading""#] {
        let name = attr.split('=').next().unwrap();
        refused(
            &format!(r#"<div ui="skeleton" {attr}></div>"#),
            "E0517",
            &format!("`{name}` on a `ui=\"skeleton\"`"),
        );
    }
    ok(r#"<div ui="skeleton text"></div><div ui="skeleton circle">  </div>"#);
}

#[test]
fn rapport_49_b4_calendar_dates_exist_and_a_label_names_one_field() {
    for good in ["2027-02-28", "2028-02-29", "2000-02-29", "0001-01-01", "9999-12-31"] {
        assert!(html_date(good), "{good}");
    }
    for bad in [
        "2027-02-29",
        "1900-02-29",
        "2027-02-30",
        "2027-04-31",
        "0000-01-01",
        "2027-99-99",
        "2027-1-01",
    ] {
        assert!(!html_date(bad), "{bad}");
    }
    let cal = |attrs: &str| {
        format!(
            r#"<label ui="label">Day <input ui="input calendar" type="date" name="d" data-calendar-label="Pick" {attrs}></label>"#
        )
    };
    ok(&cal(r#"min="2027-01-01" max="2027-03-01" value="2027-02-28""#));
    ok(&cal(r#"value="""#));
    ok(&cal(r#"value="{{params.d}}" max="2027-01-01""#));
    refused(
        &cal(r#"min="2027-02-30""#),
        "E0517",
        "`min=\"2027-02-30\"` on a calendar is not a date",
    );
    refused(
        &cal(r#"min="0000-01-01""#),
        "E0517",
        "`min=\"0000-01-01\"` on a calendar is not a date",
    );
    refused(
        &cal(r#"value="2027-99-99""#),
        "E0517",
        "`value=\"2027-99-99\"` on a calendar is not a date",
    );
    refused(
        &cal(r#"value="2030-01-01" max="2027-01-01""#),
        "E0517",
        "`value=\"2030-01-01\"` is outside `max=\"2027-01-01\"` on a calendar",
    );
    refused(
        &cal(r#"value="2020-01-01" min="2027-01-01""#),
        "E0517",
        "`value=\"2020-01-01\"` is outside `min=\"2027-01-01\"` on a calendar",
    );
    // Un second champ sans `ui`, avant ou après le champ `ui`.
    for src in [
        r#"<label ui="label">A <input ui="input" name="a"> <input name="b"></label>"#,
        r#"<label ui="label">A <input ui="input" name="a"> <select name="b"><option>x</option></select></label>"#,
        r#"<label ui="label">A <textarea name="b"></textarea> <input ui="input" name="a"></label>"#,
    ] {
        refused(src, "E0518", "a second field inside the same `<label>`");
    }
    ok(r#"<label ui="label">A <input ui="input" name="a"> <input type="hidden" name="b" value="1"></label>"#);
    ok(r#"<label ui="label">A <input ui="input" name="a"></label> <input name="b" aria-label="B">"#);
}

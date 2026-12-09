//! Rapport n° 48 (9 décembre 2026), gravité basse : calendrier (B3),
//! contenu interactif des en-têtes et de la pagination (B5), squelette (B6),
//! message d'une barre de progression sans libellé (B8).

use lingot_syntax::parse_template;

fn ok(src: &str) {
    let (_, errs) = parse_template(0, "t.html", src);
    assert!(errs.is_empty(), "{src}: {errs:?}");
}

fn refused(src: &str, code: &str, msg: &str) {
    let (_, errs) = parse_template(0, "t.html", src);
    let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty());
}

fn pager(links: &str) -> String {
    format!(
        r#"<table ui="datatable"><thead><tr><th ui="sort title">T</th></tr></thead><tbody>{{{{#each rows.rows as r}}}}<tr><td>x</td></tr>{{{{/each}}}}</tbody></table><nav ui="paginator rows" aria-label="P">{links}</nav>"#
    )
}

#[test]
fn b3_a_calendar_has_no_step_and_date_bounds_in_order() {
    let cal = |attrs: &str| {
        // Tranche 4 (9 décembre 2026), changement délibéré : le bouton du
        // calendrier est nommé par `data-calendar-label`, désormais exigé.
        format!(
            r#"<label ui="label">Day <input ui="input calendar" type="date" name="d" data-calendar-label="Pick" {attrs}></label>"#
        )
    };
    ok(&cal(r#"min="2026-12-07" max="2027-01-31""#));
    ok(&cal(r#"min="{{params.from}}" max="2027-01-31""#));
    refused(&cal(r#"step="7" min="2026-12-07""#), "E0517", "`step` on a calendar");
    refused(
        &cal(r#"min="2027-02-01" max="2027-01-31""#),
        "E0517",
        "`min=\"2027-02-01\"` is after `max=\"2027-01-31\"` on a calendar",
    );
    refused(
        &cal(r#"min="tomorrow""#),
        "E0517",
        "`min=\"tomorrow\"` on a calendar is not a date",
    );
    refused(
        &cal(r#"max="2027-13-01""#),
        "E0517",
        "`max=\"2027-13-01\"` on a calendar is not a date",
    );
}

#[test]
fn b5_no_control_inside_a_sortable_header_or_a_paginator() {
    for (tag, inner) in [("a", r#"<a href="/x">T</a>"#), ("button", "<button>S</button>")] {
        refused(
            &format!(
                r#"<table ui="datatable"><thead><tr><th ui="sort title">{inner}</th></tr></thead><tbody>{{{{#each rows.rows as r}}}}<tr><td>x</td></tr>{{{{/each}}}}</tbody></table>"#
            ),
            "E0517",
            &format!("a `<{tag}>` inside a sortable header"),
        );
    }
    refused(
        &pager(r#"<a rel="next">N</a><button>More</button>"#),
        "E0517",
        "a `<button>` in a paginator",
    );
    for (name, attr) in [("tabindex", "tabindex=\"-1\""), ("target", "target=\"_blank\"")] {
        refused(
            &pager(&format!(r#"<a rel="next" {attr}>N</a>"#)),
            "E0517",
            &format!("`{name}` on a link of a paginator"),
        );
    }
}

#[test]
fn b6_a_skeleton_is_empty_and_lingot_hides_it() {
    ok(r#"<div ui="skeleton text"></div><span ui="skeleton circle"></span>"#);
    refused(
        r#"<div ui="skeleton"><a href="/">x</a></div>"#,
        "E0517",
        "a `<a>` inside a skeleton",
    );
    refused(
        r#"<div ui="skeleton" aria-hidden="false"></div>"#,
        "E0517",
        "`aria-hidden` on a `ui=\"skeleton\"`: Lingot sets it",
    );
}

#[test]
fn b8_a_progress_bar_without_label_is_named_as_such() {
    refused(
        r#"<progress ui="progress" value="3" max="10"></progress>"#,
        "E0518",
        "progress bar has no label",
    );
    refused(
        r#"<meter ui="meter" value="0.3"></meter>"#,
        "E0518",
        "meter has no label",
    );
}

#[test]
fn b3_a_label_names_one_field() {
    // Tranche 4, changement délibéré : `data-calendar-label` exigé.
    ok(
        r#"<label ui="label">From <input ui="input calendar" type="date" name="a" data-calendar-label="Pick"></label><label ui="label">To <input ui="input calendar" type="date" name="b" data-calendar-label="Pick"></label>"#,
    );
    refused(
        r#"<label ui="label">From to <input ui="input calendar" type="date" name="a" data-calendar-label="Pick"> <input ui="input calendar" type="date" name="b" data-calendar-label="Pick"></label>"#,
        "E0518",
        "a second field inside the same `<label>`",
    );
}

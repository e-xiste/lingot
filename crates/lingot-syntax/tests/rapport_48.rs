//! Rapport n° 48 (9 décembre 2026) : composants de navigation (M5, M6) et
//! bouton à icône seule (M3). Un test par défaut corrigé.

use lingot_syntax::parse_template;

fn ok(src: &str) -> String {
    let (t, errs) = parse_template(0, "t.html", src);
    assert!(errs.is_empty(), "{src}: {errs:?}");
    format!("{:?}", t.nodes)
}

fn refused(src: &str, code: &str, msg: &str) {
    let (_, errs) = parse_template(0, "t.html", src);
    let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty());
}

const TABLE: &str = r#"<table ui="datatable"><thead><tr><th ui="sort title">T</th></tr></thead><tbody>{{#each rows.rows as r}}<tr><td>{{r.title}}</td></tr>{{/each}}</tbody></table>"#;

fn pager(links: &str) -> String {
    format!(r#"{TABLE}<nav ui="paginator rows" aria-label="P">{links}</nav>"#)
}

#[test]
fn m5_paginator_links_are_always_written() {
    ok(&pager(r#"<a rel="first">F</a><a rel="next">N</a>"#));
    for links in [
        r#"<a rel="first">F</a>{{#if params.sort}}<a rel="next">N</a>{{/if}}"#,
        r#"{{#each rows.rows as r}}<a rel="next">N</a>{{/each}}"#,
        r#"{{#if x}}<a rel="next">N</a>{{else}}<a rel="next">M</a>{{/if}}"#,
    ] {
        refused(
            &pager(links),
            "E0517",
            "a link of a paginator inside `{{#if}}` or `{{#each}}`",
        );
    }
}

#[test]
fn m5_a_sortable_header_is_written_once_with_a_text() {
    refused(
        r#"<table ui="datatable"><thead><tr>{{#each rows.rows as r}}<th ui="sort title">T</th>{{/each}}</tr></thead><tbody>{{#each rows.rows as r}}<tr><td>x</td></tr>{{/each}}</tbody></table>"#,
        "E0517",
        "a sortable header inside `{{#each}}`",
    );
    for inner in ["{{#if x}}T{{/if}}", "{{params.cursor}}", " "] {
        refused(
            &format!(
                r#"<table ui="datatable"><thead><tr><th ui="sort title">{inner}</th></tr></thead><tbody>{{{{#each rows.rows as r}}}}<tr><td>x</td></tr>{{{{/each}}}}</tbody></table>"#
            ),
            "E0518",
            "the sortable header `title` has no text",
        );
    }
    // Un texte dans les deux branches, ou un message traduit : admis.
    for inner in ["{{#if x}}T{{else}}U{{/if}}", "{{t 'title'}}"] {
        ok(&format!(
            r#"<table ui="datatable"><thead><tr><th ui="sort title">{inner}</th></tr></thead><tbody>{{{{#each rows.rows as r}}}}<tr><td>x</td></tr>{{{{/each}}}}</tbody></table>"#
        ));
    }
}

#[test]
fn m5_one_current_element_always_written() {
    let crumb = |inner: &str| format!(r#"<nav ui="breadcrumb" aria-label="B">{inner}</nav>"#);
    ok(&crumb(
        r#"<ol><li><a href="/">H</a></li><li><span aria-current="page">X</span></li></ol>"#,
    ));
    refused(
        &crumb(r#"<ol><li><a href="/">H</a></li><li>{{#if x}}<span aria-current="page">X</span>{{/if}}</li></ol>"#),
        "E0517",
        "`aria-current` inside `{{#if}}` or `{{#each}}` in a breadcrumb",
    );
    refused(
        &crumb(r#"<ol><li><span aria-current="page">H</span></li><li><a href="/x">X</a></li></ol>"#),
        "E0517",
        "the current page of a breadcrumb is not its last item",
    );
    refused(
        &crumb(r#"<ul><li><span aria-current="page">X</span></li></ul>"#),
        "E0517",
        "a breadcrumb with a `<ul>`",
    );
    refused(
        &crumb(r#"<p><span aria-current="page">X</span></p>"#),
        "E0517",
        "a breadcrumb without an `<ol>`",
    );
    refused(
        &crumb(r#"<ol><li><span aria-current="step">X</span></li></ol>"#),
        "E0517",
        "`aria-current` in a breadcrumb is not `\"page\"`",
    );
    ok(
        r#"<ol ui="steps"><li><a href="/a">A</a></li><li aria-current="step"><span>B</span></li><li><span>C</span></li></ol>"#,
    );
    refused(
        r#"<ol ui="steps"><li aria-current="step"><span>A</span></li><li aria-current="step"><span>B</span></li></ol>"#,
        "E0517",
        "two `aria-current` in steps",
    );
    refused(
        r#"<ol ui="steps">{{#each rows as r}}<li aria-current="step"><span>A</span></li>{{/each}}</ol>"#,
        "E0517",
        "`aria-current` inside `{{#if}}` or `{{#each}}` in steps",
    );
    refused(
        r#"<ol ui="steps"><li aria-current="page"><span>A</span></li></ol>"#,
        "E0517",
        "`aria-current` in steps is not `\"step\"`",
    );
    ok(r#"<nav ui="sidenav" aria-label="S"><a href="/" aria-current="page">A</a><a href="/b">B</a></nav>"#);
    ok(r#"<nav ui="sidenav" aria-label="S"><a href="/">A</a></nav>"#);
    refused(
        r#"<nav ui="sidenav" aria-label="S"><a href="/" aria-current="page">A</a><a href="/b" aria-current="page">B</a></nav>"#,
        "E0517",
        "two `aria-current` in a side navigation",
    );
}

#[test]
fn m6_navigations_and_paginator_links_have_a_name() {
    for (c, inner) in [
        ("paginator rows", r#"<a rel="next">N</a>"#),
        ("breadcrumb", r#"<ol><li><span aria-current="page">X</span></li></ol>"#),
        ("sidenav", r#"<a href="/">A</a>"#),
    ] {
        let comp = c.split(' ').next().unwrap();
        for label in [r#"aria-label="""#, r#"aria-label="  ""#] {
            refused(
                &format!(r#"{TABLE}<nav ui="{c}" {label}>{inner}</nav>"#),
                "E0518",
                &format!("a `<nav ui=\"{comp}\">` has no name"),
            );
        }
        ok(&format!(
            r#"{TABLE}<h2 id="n">Nav</h2><nav ui="{c}" aria-labelledby="n">{inner}</nav>"#
        ));
    }
    refused(
        &pager(r#"<a rel="first">F</a><a rel="next"></a>"#),
        "E0518",
        "a link of a paginator has no text",
    );
    refused(
        &pager(r#"<a rel="next">{{#if x}}N{{/if}}</a>"#),
        "E0518",
        "a link of a paginator has no text",
    );
    ok(&pager(
        r#"<a rel="next"><svg ui="icon chevron-right"></svg><span class="sr-only">Next</span></a>"#,
    ));
}

#[test]
fn m3_a_button_with_an_avatar_or_two_icons_keeps_its_width() {
    // Avatar décoratif, chevron, texte caché : le bouton n'est pas carré.
    let t = ok(
        r#"<button ui="button text" popovertarget="m"><span ui="avatar circle" aria-hidden="true">A</span><svg ui="icon chevron-down"></svg><span class="sr-only">Account</span></button><div ui="menu" id="m"><a href="/">x</a></div>"#,
    );
    assert!(!t.contains("ui-button-icon-only"), "{t}");
    let t = ok(
        r#"<button ui="button"><svg ui="icon plus"></svg><svg ui="icon chevron-down"></svg><span class="sr-only">Add</span></button>"#,
    );
    assert!(!t.contains("ui-button-icon-only"), "{t}");
    let t = ok(
        r#"<button ui="button"><img src="/a.png" alt="" width="20" height="20"><span class="sr-only">Me</span></button>"#,
    );
    assert!(!t.contains("ui-button-icon-only"), "{t}");
    // Une icône seule : carré, comme avant.
    let t = ok(r#"<button ui="button"><svg ui="icon plus"></svg><span class="sr-only">Add</span></button>"#);
    assert!(t.contains("ui-button-icon-only"), "{t}");
}

#[test]
fn m2_the_empty_cell_holds_its_content_in_a_sticky_box() {
    let t = ok(
        r#"<table ui="datatable"><tbody>{{#each rows.rows as r}}<tr><td>x</td></tr>{{else}}<tr><td colspan="2" ui="empty"><p>None</p><a href="/">All</a></td></tr>{{/each}}</tbody></table>"#,
    );
    assert!(
        t.contains(
            r#"Text("<td colspan=\"2\" class=\"ui-empty\">"), Text("<div class=\"ui-empty-box\">"), Text("<p>")"#
        ),
        "{t}"
    );
    assert!(t.contains(r#"Text("</a>"), Text("</div>"), Text("</td>")"#), "{t}");
    // Une cellule ouverte dans un bloc se ferme dans le même.
    refused(
        r#"<table ui="datatable"><tbody><tr>{{#if x}}<td ui="empty">None{{/if}}</td></tr></tbody></table>"#,
        "E0517",
        "`</td>` closes a `ui=\"empty\"` cell in another block",
    );
}

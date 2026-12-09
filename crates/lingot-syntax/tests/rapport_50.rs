//! Rapport n° 50 (9 décembre 2026) : les fiches `empty` et `button`
//! annonçaient des règles que le gabarit ne vérifiait pas (B4, B5) ; la
//! correction d'un menu dans une boucle était celle du dialogue (B6) ; un
//! lien `mailto:` interpolé était refusé sans dire pourquoi (A5).

use lingot_syntax::parse_template;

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

#[test]
fn b4_an_empty_state_is_not_repeated_by_a_loop() {
    let msg = "a `ui=\"empty\"` in the body of `{{#each}}`: it would show once per row";
    for src in [
        r#"<ul>{{#each notes.rows as n}}<li ui="empty">x</li>{{/each}}</ul>"#,
        r#"<ul>{{#each notes.rows as n}}{{#if n.title}}<li>a</li>{{else}}<li ui="empty">x</li>{{/if}}{{/each}}</ul>"#,
    ] {
        let fix = refused(src, "E0517", msg);
        assert!(fix.contains("{{else}}"), "{fix}");
    }
    // Dans le `{{else}}` de la boucle, hors boucle, dans le `{{else}}` d'une
    // boucle imbriquée : un état vide par liste vide.
    ok(r#"<ul>{{#each notes.rows as n}}<li>{{n.title}}</li>{{else}}<li ui="empty">x</li>{{/each}}</ul>"#);
    ok(r#"{{#if notes.rows}}<p>a</p>{{else}}<div ui="empty">x</div>{{/if}}<div ui="empty">y</div>"#);
    ok(
        r#"{{#each groups.rows as g}}<ul>{{#each g.items as i}}<li>{{i.name}}</li>{{else}}<li ui="empty">x</li>{{/each}}</ul>{{/each}}"#,
    );
    // Après la boucle, l'état vide est de nouveau permis.
    ok(r#"{{#each notes.rows as n}}<p>{{n.title}}</p>{{/each}}<div ui="empty">x</div>"#);
}

#[test]
fn b5_a_link_button_has_an_href() {
    let fix = refused(
        r#"<a ui="button">Go</a>"#,
        "E0517",
        "an `<a ui=\"button\">` has no `href`",
    );
    assert!(fix.contains("<button ui=\"button\">"), "{fix}");
    ok(r#"<a ui="button" href="/">Go</a><button ui="button">Go</button>"#);
}

#[test]
fn b6_a_menu_in_a_loop_has_its_own_fix() {
    let menu = refused(
        r#"{{#each notes.rows as n}}<button popovertarget="m">More</button><div ui="menu" id="m"><a href="/">Edit</a></div>{{/each}}"#,
        "E0517",
        "a `ui=\"menu\"` inside `{{#each}}`",
    );
    assert!(!menu.contains("<details>"), "{menu}");
    assert!(menu.contains("in the row itself"), "{menu}");
    let dialog = refused(
        r#"{{#each notes.rows as n}}<dialog ui="dialog" id="d" aria-label="Delete"><p>x</p></dialog>{{/each}}"#,
        "E0517",
        "a `ui=\"dialog\"` inside `{{#each}}`",
    );
    assert!(dialog.contains("<details>"), "{dialog}");
}

#[test]
fn a5_an_interpolated_mailto_says_it_is_refused_on_purpose() {
    for (src, scheme) in [
        (r#"<a href="mailto:{{c.email}}">Write</a>"#, "mailto:"),
        (r#"<a href="tel:{{c.phone}}">Call</a>"#, "tel:"),
    ] {
        let fix = refused(
            src,
            "E0502",
            &format!("`{scheme}` link in attribute `href` contains an interpolation"),
        );
        assert!(fix.contains("literal only"), "{fix}");
    }
    ok(r#"<a href="mailto:contact@example.com">Write</a><a href="tel:+33100000000">Call</a>"#);
}

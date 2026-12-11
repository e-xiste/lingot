//! Rapport du testeur n° 65 (12 décembre 2026) : ce que l'analyse d'un
//! gabarit admet de nouveau (étapes à venir en texte), ce qu'elle refuse
//! désormais (adresses d'étapes équivalentes, profil, attribut d'agenda mal
//! écrit), et la valeur d'un champ de date ou d'heure.

use lingot_syntax::parse_template;
use lingot_syntax::template::{Fmt, InputKind, TNode};

fn errs(src: &str) -> Vec<lingot_syntax::Diagnostic> {
    parse_template(0, "t.html", src).1
}

fn ok(src: &str) {
    let e = errs(src);
    assert!(e.is_empty(), "{src}: {e:?}");
}

fn refused(src: &str, code: &str, msg: &str) {
    let e = errs(src);
    let e = e.first().unwrap_or_else(|| panic!("no error for {src}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{src}");
    assert!(!e.fix.is_empty(), "{src}: no fix");
    assert!(e.line > 0, "{src}: no position");
}

fn steps(a: &str, b: &str) -> String {
    format!(r#"<ol ui="steps"><li><a href="{a}">One</a></li><li><a href="{b}">Two</a></li></ol>"#)
}

/// N1 : des étapes faites en liens et des étapes à venir en texte ; seul ce
/// qui ne peut marquer aucune étape est refusé.
#[test]
fn coming_steps_may_be_plain_text() {
    for src in [
        r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li><a href="/pay">Pay</a></li><li>Done</li></ol>"#,
        r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li>Pay</li><li>Done</li></ol>"#,
        r#"<ol ui="steps"><li>Cart</li><li><a href="/pay">Pay</a></li><li><span>Done</span></li></ol>"#,
        r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li><a href="https://example.com/pay">Pay</a></li><li>Done</li></ol>"#,
    ] {
        let (t, e) = parse_template(0, "t.html", src);
        assert!(e.is_empty(), "{src}: {e:?}");
        assert_eq!(
            t.nodes.iter().filter(|n| matches!(n, TNode::StepsEnd)).count(),
            1,
            "{src}"
        );
    }
    refused(
        r#"<ol ui="steps"><li><a href="https://example.com/a">Cart</a></li><li>Pay</li></ol>"#,
        "E0517",
        "no step links to a page of the application",
    );
    refused(
        r##"<ol ui="steps"><li><a href="#">Cart</a></li><li>Pay</li></ol>"##,
        "E0517",
        "no step links to a page of the application",
    );
    refused(
        r#"<ol ui="steps"><li>Cart</li><li>Pay</li></ol>"#,
        "E0517",
        "steps without a current step",
    );
}

/// n8 : deux écritures d'une même adresse sont une adresse.
#[test]
fn two_steps_of_one_address_however_written_are_refused() {
    for (a, b) in [
        ("/t?a=1&amp;b=2", "/t?b=2&amp;a=1"),
        ("/t?a=1", "/t?a=1&amp;"),
        ("/t", "/t?"),
        ("/t?a=x%20y", "/t?a=x+y"),
        ("/t?a=%61", "/t?a=a"),
        ("/t?a=1", "/t?a=1#top"),
        ("/t?view={{params.view}}", "/t?view={{params.view}}"),
    ] {
        let e = errs(&steps(a, b));
        let e = e.first().unwrap_or_else(|| panic!("no error for {a} and {b}"));
        assert_eq!(e.code, "E0517", "{a} {b}");
        assert!(e.message.starts_with("two steps link to `"), "{}", e.message);
        assert!(e.fix.contains("give each step its own address"), "{}", e.fix);
    }
    // Des adresses qui diffèrent restent admises.
    for (a, b) in [
        ("/t?a=1", "/t?a=2"),
        ("/t?a=x+y", "/t?a=x%2By"),
        ("/t?a=A", "/t?a=a"),
        ("/t?view={{params.view}}", "/t?view={{params.other}}"),
        ("/t/{{m.id}}", "/t/{{m.id}}"),
    ] {
        ok(&steps(a, b));
    }
}

/// N4 : la valeur d'un champ `datetime-local`, `date` ou `time` devient une
/// sortie que le vérificateur met en forme selon son type.
#[test]
fn the_value_of_a_date_or_time_field_is_formatted_by_its_type() {
    for (ty, kind) in [
        ("datetime-local", InputKind::DateTime),
        ("date", InputKind::Date),
        ("time", InputKind::Time),
    ] {
        // L'ordre des attributs ne compte pas.
        for src in [
            format!(r#"<label>At <input type="{ty}" name="at" value="{{{{e.at}}}}"></label>"#),
            format!(r#"<label>At <input value="{{{{e.at}}}}" name="at" type="{ty}"></label>"#),
        ] {
            let (t, e) = parse_template(0, "t.html", &src);
            assert!(e.is_empty(), "{src}: {e:?}");
            let found = t.nodes.iter().any(
                |n| matches!(n, TNode::Fmt { path, kind: Fmt::Input(k), .. } if *k == kind && path.join(".") == "e.at"),
            );
            assert!(found, "{src}: {:?}", t.nodes);
        }
    }
    // Un autre champ, ou une valeur composée, reste écrit tel quel.
    for src in [
        r#"<label>At <input type="text" name="at" value="{{e.at}}"></label>"#,
        r#"<label>At <input type="date" name="at" value="{{e.y}}-01-01"></label>"#,
    ] {
        let (t, e) = parse_template(0, "t.html", src);
        assert!(e.is_empty(), "{src}: {e:?}");
        assert!(!t.nodes.iter().any(|n| matches!(n, TNode::Fmt { .. })), "{src}");
    }
}

const PROFILE: &str = r#"<header ui="profile"><span ui="avatar xlarge circle" aria-hidden="true">AL</span><div><h2>Ada</h2></div><dl><div><dt>Posts</dt><dd>128</dd></div></dl></header>"#;

/// n11 : un compteur dit son nom puis sa valeur ; aucun texte hors des
/// parties d'un profil.
#[test]
fn a_profile_refuses_a_value_before_its_name_and_a_loose_text() {
    ok(PROFILE);
    ok(&PROFILE.replace(
        "<div><dt>Posts</dt><dd>128</dd></div>",
        "{{#each counts.rows as c}}<div><dt>{{c.name}}</dt><dd>{{c.n}}</dd></div>{{/each}}",
    ));
    refused(
        &PROFILE.replace("<dt>Posts</dt><dd>128</dd>", "<dd>128</dd><dt>Posts</dt>"),
        "E0517",
        "a `<dd>` before its `<dt>` in a counter of a `ui=\"profile\"`",
    );
    refused(
        &PROFILE.replace("</div><dl>", "</div>Member since 2019<dl>"),
        "E0517",
        "a text outside the parts of a `ui=\"profile\"`",
    );
}

/// n11 : `data-schedulerdate` est une faute de frappe, pas un attribut
/// libre ; n3 : un neuvième texte, facultatif, nomme « +N ».
#[test]
fn an_agenda_refuses_a_misspelt_attribute_and_takes_a_ninth_text() {
    let agenda = |attrs: &str, labels: &str| {
        format!(
            r#"<div ui="scheduler" lang="en" aria-label="Team agenda" {attrs} data-scheduler-labels="{labels}">
  {{{{#each meetings.rows as m}}}}<a href="/m/{{{{m.id}}}}" data-start="{{{{m.starts_at}}}}">{{{{m.title}}}}</a>{{{{/each}}}}
</div>"#
        )
    };
    let seven = "Previous|Next|Today|Day|Week|Month|No event";
    ok(&agenda("data-scheduler-date=\"{{params.day}}\"", seven));
    ok(&agenda(
        "data-scheduler-date=\"{{params.day}}\"",
        &format!("{seven}|Some events are not shown|more"),
    ));
    refused(
        &agenda("data-schedulerdate=\"{{params.day}}\"", seven),
        "E0548",
        "`data-schedulerdate` is not an attribute of an agenda",
    );
    refused(
        &agenda("data-scheduler-date=\"{{params.day}}\"", &format!("{seven}|a|b|c")),
        "E0518",
        "`data-scheduler-labels` names 10 of the 7 texts of an agenda",
    );
}

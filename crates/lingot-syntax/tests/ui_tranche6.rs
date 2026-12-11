//! Composants d'interface, tranche 6 (12 décembre 2026) : mot de passe, code
//! à usage unique, note en étoiles, agenda, bannière de profil, et l'étape
//! courante que Lingot marque.

use lingot_syntax::parse_template;
use lingot_syntax::template::TNode;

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
}

/// Le HTML écrit à la compilation ; `?` pour ce que le serveur écrit.
fn html(src: &str) -> String {
    let (t, e) = parse_template(0, "t.html", src);
    assert!(e.is_empty(), "{src}: {e:?}");
    let mut out = String::new();
    for n in &t.nodes {
        match n {
            TNode::Text(s) => out.push_str(s),
            _ => out.push('?'),
        }
    }
    out
}

const PW: &str = r#"<label ui="label">Password <input ui="password" type="password" name="password" autocomplete="current-password" data-password-labels="Show password"></label>"#;

#[test]
fn a_password_says_which_one_it_is_and_names_its_button() {
    let h = html(PW);
    assert!(h.contains(r#"class="ui-inputtext ui-password""#), "{h}");
    assert!(h.contains(r#"data-password-labels="Show password""#), "{h}");
    ok(&PW.replace("ui=\"password\"", "ui=\"password fluid large filled\""));
    refused(
        &PW.replace(" autocomplete=\"current-password\"", ""),
        "E0517",
        "a `ui=\"password\"` without `autocomplete=\"current-password\"` or `\"new-password\"`",
    );
    refused(
        &PW.replace("current-password", "off"),
        "E0517",
        "a `ui=\"password\"` without `autocomplete=\"current-password\"` or `\"new-password\"`",
    );
    refused(
        &PW.replace(" data-password-labels=\"Show password\"", ""),
        "E0518",
        "a `ui=\"password\"` has no texts",
    );
    refused(
        &PW.replace("\"Show password\"", "\" \""),
        "E0518",
        "a `ui=\"password\"` has no texts",
    );
    refused(
        &PW.replace("\"Show password\"", "\"Show|Hide\""),
        "E0518",
        "`data-password-labels` names 2 of the 1 texts of this password",
    );
    // Un autre type de champ n'est pas un mot de passe.
    let e = errs(&PW.replace("type=\"password\"", "type=\"text\""));
    assert_eq!(e[0].code, "E0517", "{e:?}");
    // Un message traduit porte les textes.
    ok(&PW.replace("\"Show password\"", "\"{{t 'password.show'}}\""));
}

#[test]
fn the_strength_meter_is_for_a_new_password_and_has_four_texts() {
    let new = PW
        .replace("ui=\"password\"", "ui=\"password meter\"")
        .replace("current-password", "new-password")
        .replace("\"Show password\"", "\"Show password|Weak|Medium|Strong\"");
    assert!(html(&new).contains("ui-password-meter"));
    refused(
        &new.replace("new-password", "current-password"),
        "E0517",
        "`meter` on a password that is not chosen here",
    );
    refused(
        &new.replace("|Strong", ""),
        "E0518",
        "`data-password-labels` names 3 of the 4 texts of this password",
    );
    let e = errs(&new.replace("|Strong", ""));
    assert!(e[0].fix.contains("Show password|Weak|Medium|Strong"), "{}", e[0].fix);
}

const OTP: &str = r#"<label ui="label">Code <input ui="inputotp" name="code" maxlength="6"></label>"#;

#[test]
fn a_one_time_code_is_one_field_set_for_a_code() {
    let h = html(OTP);
    for part in [
        r#"class="ui-inputtext ui-inputotp""#,
        r#"autocomplete="one-time-code""#,
        r#"inputmode="numeric""#,
        r#"pattern="[0-9]*""#,
        r#"maxlength="6""#,
    ] {
        assert!(h.contains(part), "{part} in {h}");
    }
    let t = html(&OTP.replace("\"inputotp\"", "\"inputotp text large\""));
    assert!(
        t.contains("ui-inputotp-text") && t.contains(r#"autocapitalize="characters""#),
        "{t}"
    );
    assert!(!t.contains("inputmode") && !t.contains("pattern"), "{t}");
    for bad in [
        "",
        " maxlength=\"3\"",
        " maxlength=\"9\"",
        " maxlength=\"{{n}}\"",
        " maxlength=\"six\"",
    ] {
        refused(
            &OTP.replace(" maxlength=\"6\"", bad),
            "E0517",
            "a `ui=\"inputotp\"` without `maxlength` from 4 to 8",
        );
    }
    // Ce que Lingot pose ne se remplace pas (rapport n° 64, m16 ; règle
    // changée le 12 décembre 2026 : avant, l'attribut de l'auteur était
    // gardé à la place de celui de Lingot).
    for own in ["inputmode=\"text\"", "autocomplete=\"off\"", "pattern=\"[a-f]*\""] {
        refused(
            &OTP.replace("name=\"code\"", &format!("name=\"code\" {own}")),
            "E0517",
            &format!("`{}` on a `ui=\"inputotp\"`", own.split('=').next().unwrap()),
        );
    }
    // Un code a un libellé, comme tout champ.
    let e = errs(r#"<input ui="inputotp" name="code" maxlength="6">"#);
    assert_eq!(e[0].code, "E0518", "{e:?}");
}

const STARS: &str = r#"<fieldset ui="rating"><legend>Your rating</legend><label><input type="radio" name="score" value="1"> 1 star</label><label><input type="radio" name="score" value="2"> 2 stars</label><label><input type="radio" name="score" value="3" checked> 3 stars</label></fieldset>"#;

#[test]
fn a_rating_to_choose_is_a_group_of_radio_buttons_in_order() {
    let h = html(STARS);
    assert!(h.contains(r#"<fieldset class="ui-rating">"#), "{h}");
    assert!(!h.contains("role="), "{h}");
    ok(&STARS.replace("\"rating\"", "\"rating large\""));
    refused(
        &STARS.replace("<legend>Your rating</legend>", ""),
        "E0518",
        "a `<fieldset ui=\"rating\">` whose first element is `<label>`, not `<legend>`",
    );
    refused(
        &STARS.replace(" 2 stars", ""),
        "E0518",
        "a star of a `ui=\"rating\"` is empty: it has no name",
    );
    refused(
        &STARS.replace(
            "type=\"radio\" name=\"score\" value=\"2\"",
            "type=\"checkbox\" name=\"score\" value=\"2\"",
        ),
        "E0517",
        "a `<input>` that is not a plain radio button in a `ui=\"rating\"`",
    );
    refused(
        &STARS.replace("name=\"score\" value=\"2\"", "name=\"other\" value=\"2\""),
        "E0517",
        "radio buttons named `score` and `other` in one `ui=\"rating\"`",
    );
    refused(
        &STARS.replace("value=\"2\"", "value=\"4\""),
        "E0517",
        "star 2 of a `ui=\"rating\"` has not `value=\"2\"`",
    );
    refused(
        &STARS.replace(" name=\"score\" value=\"3\" checked", " value=\"3\""),
        "E0517",
        "a radio button without `name` in a `ui=\"rating\"`",
    );
    refused(
        r#"<fieldset ui="rating"><legend>Your rating</legend><label><input type="radio" name="score" value="1"> 1 star</label></fieldset>"#,
        "E0517",
        "a `ui=\"rating\"` with 1 stars",
    );
    refused(
        &STARS.replace("</fieldset>", "<p>Help</p></fieldset>"),
        "E0517",
        "a `<p>` in a `ui=\"rating\"`",
    );
    refused(
        &STARS.replace("<fieldset ui=\"rating\">", "<fieldset ui=\"rating\" data-rating=\"3\">"),
        "E0517",
        "`data-rating` outside a read `ui=\"rating\"`",
    );
    refused(
        &STARS.replace(
            "type=\"radio\" name=\"score\" value=\"1\"",
            "type=\"radio\" role=\"switch\" name=\"score\" value=\"1\"",
        ),
        "E0517",
        "`role` on a `<input>` inside a `ui=\"rating\"`",
    );
}

#[test]
fn a_rating_to_read_is_a_named_image_with_its_half_stars() {
    let h = html(r#"<span ui="rating" aria-label="3.5 out of 5" data-rating="3.5"></span>"#);
    assert_eq!(
        h,
        r#"<span aria-label="3.5 out of 5" class="ui-rating ui-rating-read" role="img" data-stars="7"></span>"#
    );
    for (written, stars) in [("0", "0"), ("5", "10"), (" 2 ", "4"), ("4.50", "9")] {
        let h = html(&format!(
            r#"<span ui="rating small" aria-label="x" data-rating="{written}"></span>"#
        ));
        assert!(h.contains(&format!(r#"data-stars="{stars}""#)), "{written}: {h}");
        assert!(!h.contains("data-rating"), "{h}");
    }
    // Une valeur de la page : le serveur écrit les demi-étoiles.
    let (t, e) = parse_template(
        0,
        "t.html",
        r#"<span ui="rating" aria-label="{{p.score}} out of 5" data-rating="{{p.score}}"></span>"#,
    );
    assert!(e.is_empty(), "{e:?}");
    assert!(
        t.nodes
            .iter()
            .any(|n| matches!(n, TNode::Stars { path, .. } if path.join(".") == "p.score")),
        "{:?}",
        t.nodes
    );
    for bad in ["5.5", "-1", "3.2", "four", ""] {
        refused(
            &format!(r#"<span ui="rating" aria-label="x" data-rating="{bad}"></span>"#),
            "E0517",
            &format!("`data-rating=\"{bad}\"` is not a rating"),
        );
    }
    refused(
        r#"<span ui="rating" aria-label="x" data-rating="{{a}}.5"></span>"#,
        "E0517",
        "`data-rating` mixes text and values",
    );
    refused(
        r#"<span ui="rating" aria-label="x"></span>"#,
        "E0517",
        "a read `ui=\"rating\"` without `data-rating`",
    );
    refused(
        r#"<span ui="rating" data-rating="3"></span>"#,
        "E0518",
        "a read `ui=\"rating\"` has no name",
    );
    refused(
        r#"<span ui="rating" aria-label="x" data-rating="3">3</span>"#,
        "E0517",
        "a read `ui=\"rating\"` has content",
    );
    refused(
        r#"<span ui="rating" role="img" aria-label="x" data-rating="3"></span>"#,
        "E0517",
        "`role` on a `ui=\"rating\"` element: Lingot sets it",
    );
    // Ailleurs, `data-rating` est un attribut de l'application, écrit tel quel.
    assert_eq!(html(r#"<p data-rating="3">x</p>"#), r#"<p data-rating="3">x</p>"#);
}

const PROFILE: &str = r#"<header ui="profile"><img src="/static/c.jpg" alt="" width="800" height="200"><span ui="avatar">A</span><div><h1>Ada Lovelace</h1><p>Mathematician</p></div><div><a ui="button" href="/follow">Follow</a></div><dl><div><dt>Posts</dt><dd>128</dd></div></dl></header>"#;

#[test]
fn a_profile_banner_has_an_avatar_and_a_heading_in_order() {
    let h = html(PROFILE);
    assert!(h.contains(r#"<header class="ui-profile">"#), "{h}");
    assert!(html(&PROFILE.replace("\"profile\"", "\"profile center\"")).contains("ui-profile ui-profile-center"));
    ok(&PROFILE.replace(r#"<img src="/static/c.jpg" alt="" width="800" height="200">"#, ""));
    ok(&PROFILE.replace(
        "<span ui=\"avatar\">A</span>",
        "<img ui=\"avatar\" src=\"/static/a.jpg\" alt=\"\" width=\"96\" height=\"96\">",
    ));
    refused(
        &PROFILE.replace("<span ui=\"avatar\">A</span>", ""),
        "E0517",
        "a `ui=\"profile\"` without an avatar",
    );
    refused(
        &PROFILE.replace("<h1>Ada Lovelace</h1>", "<p>Ada Lovelace</p>"),
        "E0517",
        "a `ui=\"profile\"` without a heading",
    );
    refused(
        &PROFILE.replace(
            "<span ui=\"avatar\">A</span>",
            "<span ui=\"avatar\">A</span><span ui=\"avatar\">B</span>",
        ),
        "E0517",
        "a second avatar in a `ui=\"profile\"`",
    );
    refused(
        r#"<header ui="profile"><span ui="avatar">A</span><img src="/static/c.jpg" alt="" width="8" height="2"><div><h1>Ada</h1></div></header>"#,
        "E0517",
        "the cover of a `ui=\"profile\"` is not its first element",
    );
    refused(
        &PROFILE.replace("<dl>", "<p>Hello</p><dl>"),
        "E0517",
        "a `<p>` in a `ui=\"profile\"`",
    );
    let e = errs(&PROFILE.replace("\"profile\"", "\"profile left\""));
    assert_eq!(e[0].code, "E0517", "{e:?}");
}

const AGENDA: &str = r#"<div ui="scheduler" lang="en" aria-label="Team agenda" data-scheduler-date="{{params.day}}" data-scheduler-view="{{params.view}}" data-scheduler-labels="Previous|Next|Today|Day|Week|Month|No event">
  {{#each meetings.rows as m}}
  <a href="/meetings/{{m.id}}" data-start="{{m.starts_at}}" data-end="{{m.ends_at}}" data-category="{{m.kind}}">{{m.title}}</a>
  {{/each}}
</div>"#;

#[test]
fn an_agenda_becomes_one_node_the_server_writes() {
    let (t, e) = parse_template(0, "t.html", AGENDA);
    assert!(e.is_empty(), "{e:?}");
    let [TNode::Scheduler(s), TNode::Text(close)] = t.nodes.as_slice() else {
        panic!("{:?}", t.nodes);
    };
    assert_eq!(close, "</div>");
    let text = |nodes: &[TNode]| {
        nodes
            .iter()
            .map(|n| match n {
                TNode::Text(t) => t.clone(),
                _ => "?".into(),
            })
            .collect::<String>()
    };
    // La classe de la vue s'écrit au rendu, entre les deux moitiés.
    assert_eq!(
        text(&s.open),
        r#"<div lang="en" aria-label="Team agenda" class="ui-scheduler"#
    );
    assert_eq!(text(&s.rest), r#"" role="group">"#);
    assert_eq!(text(&s.body), r#"<a href="/meetings/?">?</a>"#);
    assert_eq!((s.list.join("."), s.var.as_str()), ("meetings.rows".to_string(), "m"));
    assert_eq!(s.start.0.join("."), "m.starts_at");
    assert_eq!(s.end.as_ref().map(|p| p.0.join(".")).as_deref(), Some("m.ends_at"));
    assert_eq!(s.category.as_ref().map(|p| p.0.join(".")).as_deref(), Some("m.kind"));
    assert_eq!(s.date.as_ref().map(|p| p.0.join(".")).as_deref(), Some("params.day"));
    assert_eq!(s.view.as_ref().map(|p| p.0.join(".")).as_deref(), Some("params.view"));
    assert_eq!(
        (s.default_view, s.sunday, s.lang.as_deref()),
        ("week", false, Some("en"))
    );
    // Options : la vue de départ, la semaine qui commence le dimanche.
    let (t, e) = parse_template(
        0,
        "t.html",
        &AGENDA.replace("\"scheduler\"", "\"scheduler month sunday\""),
    );
    assert!(e.is_empty(), "{e:?}");
    let Some(TNode::Scheduler(s)) = t.nodes.first() else {
        panic!()
    };
    assert_eq!((s.default_view, s.sunday), ("month", true));
    // Un `<section>` nommé est une région : pas de rôle ajouté.
    let (t, e) = parse_template(
        0,
        "t.html",
        &AGENDA.replace("<div ui", "<section ui").replace("</div>", "</section>"),
    );
    assert!(e.is_empty(), "{e:?}");
    let Some(TNode::Scheduler(s)) = t.nodes.first() else {
        panic!()
    };
    assert_eq!(text(&s.rest), "\">");
    // Le jour, la vue, la fin et la catégorie sont facultatifs.
    ok(
        r#"<div ui="scheduler day" aria-label="Day" data-scheduler-labels="{{t 'agenda.labels'}}">{{#each a.rows as m}}<a href="/" data-start="{{m.at}}">{{m.title}}</a>{{/each}}</div>"#,
    );
}

#[test]
fn an_agenda_is_named_has_its_texts_and_one_loop_of_links() {
    refused(
        &AGENDA.replace(" aria-label=\"Team agenda\"", ""),
        "E0518",
        "a `ui=\"scheduler\"` has no name",
    );
    refused(
        &AGENDA.replace(
            " data-scheduler-labels=\"Previous|Next|Today|Day|Week|Month|No event\"",
            "",
        ),
        "E0518",
        "a `ui=\"scheduler\"` has no texts",
    );
    refused(
        &AGENDA.replace("|No event", ""),
        "E0518",
        "`data-scheduler-labels` names 6 of the 7 texts of an agenda",
    );
    refused(
        &AGENDA.replace("Previous|Next", "{{m.a}}|Next"),
        "E0518",
        "`data-scheduler-labels` reads a value of the page",
    );
    refused(
        &AGENDA.replace("{{params.day}}", "2026-12-14"),
        "E0548",
        "`data-scheduler-date` is not a parameter of the page",
    );
    refused(
        &AGENDA.replace("{{params.view}}", "{{m.view}}"),
        "E0548",
        "`data-scheduler-view` is not a parameter of the page",
    );
    refused(
        &AGENDA.replace(" data-start=\"{{m.starts_at}}\"", ""),
        "E0548",
        "the link of an event has no `data-start`",
    );
    refused(
        &AGENDA.replace("{{m.starts_at}}", "2026-12-14"),
        "E0548",
        "`data-start` is not one value of the event",
    );
    refused(
        &AGENDA.replace("{{/each}}", "{{else}}<p>None</p>{{/each}}"),
        "E0548",
        "a `<p>` in a `ui=\"scheduler\"` that is not the link of an event",
    );
    refused(
        &AGENDA.replace("{{/each}}", "{{else}}None{{/each}}"),
        "E0548",
        "`{{else}}` in the loop of a `ui=\"scheduler\"`",
    );
    refused(
        &AGENDA.replace("  {{#each", "  <p>Intro</p>{{#each"),
        "E0548",
        "a `<p>` in a `ui=\"scheduler\"` that is not the link of an event",
    );
    refused(
        &AGENDA.replace("  {{#each", "  Intro {{#each"),
        "E0548",
        "a `ui=\"scheduler\"` holds something else than the loop of its events",
    );
    refused(
        &AGENDA.replace(
            "<a href=\"/meetings/{{m.id}}\"",
            "<a class=\"font-bold\" href=\"/meetings/{{m.id}}\"",
        ),
        "E0548",
        "`class` on the link of an event: Lingot draws it",
    );
    refused(
        &AGENDA.replace(
            "{{m.title}}</a>",
            "{{m.title}}</a><a href=\"/\" data-start=\"{{m.starts_at}}\">x</a>",
        ),
        "E0548",
        "a second link in the loop of a `ui=\"scheduler\"`",
    );
    refused(
        &AGENDA.replace("{{m.title}}</a>", "{{> badge}}</a>"),
        "E0548",
        "the link of an event holds more than text and values",
    );
    refused(
        r#"<div ui="scheduler" aria-label="A" data-scheduler-labels="a|b|c|d|e|f|g"></div>"#,
        "E0548",
        "a `ui=\"scheduler\"` without events",
    );
    // Hors d'un agenda, `data-start`, `data-end` et `data-category` sont des
    // attributs de l'application : écrits tels quels.
    assert_eq!(
        html(r#"<tr data-start="a" id="r" data-category="b"><td>x</td></tr><br data-end="c" />"#),
        r#"<tr id="r" data-start="a" data-category="b"><td>x</td></tr><br data-end="c" />"#
    );
    let (t, e) = parse_template(0, "t.html", r#"<p data-start="{{m.at}}">x</p>"#);
    assert!(e.is_empty(), "{e:?}");
    assert!(
        matches!(&t.nodes[..3], [TNode::Text(a), TNode::Out { .. }, TNode::Text(b)] if a == "<p data-start=\"" && b == "\">"),
        "{:?}",
        t.nodes
    );
    refused(
        r#"<p data-scheduler-date="{{params.day}}">x</p>"#,
        "E0548",
        "`data-scheduler-date` outside a `ui=\"scheduler\"`",
    );
    refused(
        &AGENDA.replace("<div ui=\"scheduler\"", "<div role=\"application\" ui=\"scheduler\""),
        "E0517",
        "`role` on a `ui=\"scheduler\"` element: Lingot sets it",
    );
    let e = errs(&AGENDA.replace("\"scheduler\"", "\"scheduler agenda\""));
    assert_eq!(e[0].code, "E0517", "{e:?}");
    assert!(e[0].fix.contains("week") || e[0].message.contains("agenda"), "{e:?}");
}

/// Les marques d'étape courante que Lingot écrit au rendu.
fn step_marks(nodes: &[TNode]) -> Vec<usize> {
    nodes
        .iter()
        .filter_map(|n| match n {
            TNode::Current { href, step: true } => Some(href.len()),
            _ => None,
        })
        .collect()
}

#[test]
fn steps_made_of_links_are_marked_by_lingot_unless_one_is_written() {
    // Des liens seulement : chacun porte une marque, posée si son adresse
    // est celle de la page servie.
    let (t, e) = parse_template(
        0,
        "t.html",
        r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li><a href="/pay">Pay</a></li></ol>"#,
    );
    assert!(e.is_empty(), "{e:?}");
    assert_eq!(step_marks(&t.nodes), [1, 1]);
    // Une étape courante écrite l'emporte : les liens ne sont pas marqués.
    let (t, e) = parse_template(
        0,
        "t.html",
        r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li aria-current="step">Pay</li><li>Done</li></ol>"#,
    );
    assert!(e.is_empty(), "{e:?}");
    assert_eq!(step_marks(&t.nodes), [0]);
    // Ni l'un ni l'autre : toujours refusé.
    refused(
        r#"<ol ui="steps"><li>Cart</li><li>Pay</li></ol>"#,
        "E0517",
        "steps without a current step",
    );
    // Un lien d'un fil d'Ariane n'est pas une étape.
    let (t, _) = parse_template(
        0,
        "t.html",
        r#"<nav ui="breadcrumb" aria-label="Breadcrumb"><ol><li><a href="/">Home</a></li><li><span aria-current="page">Here</span></li></ol></nav>"#,
    );
    assert!(step_marks(&t.nodes).is_empty());
}

//! Rapport du testeur n° 64 (12 décembre 2026), tranche 6 des composants :
//! ce que l'analyse d'un gabarit refuse désormais, avec sa correction.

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
    assert!(e.line > 0, "{src}: no position");
}

const AGENDA: &str = r#"<div ui="scheduler" lang="en" aria-label="Team agenda" data-scheduler-date="{{params.day}}" data-scheduler-view="{{params.view}}" data-scheduler-labels="Previous|Next|Today|Day|Week|Month|No event">
  {{#each meetings.rows as m}}
  <a href="/meetings/{{m.id}}" data-start="{{m.starts_at}}" data-end="{{m.ends_at}}">{{m.title}}</a>
  {{/each}}
</div>"#;

/// m4 : un attribut `data-scheduler-*` que l'agenda ne lit pas, un texte
/// vide, un lien vide ou qui porte un élément.
#[test]
fn an_agenda_refuses_what_it_would_not_read() {
    ok(AGENDA);
    for attr in ["data-scheduler-first-day", "data-scheduler-hours", "data-scheduler-vue"] {
        refused(
            &AGENDA.replace(" lang=\"en\"", &format!(" lang=\"en\" {attr}=\"1\"")),
            "E0548",
            &format!("`{attr}` is not an attribute of an agenda"),
        );
    }
    // Sept textes, ou huit : le huitième dit qu'une vue pleine a coupé.
    ok(&AGENDA.replace("|No event", "|No event|Not everything is shown"));
    refused(
        &AGENDA.replace("|Today|", "| |"),
        "E0518",
        "text 3 of `data-scheduler-labels` is empty",
    );
    refused(
        &AGENDA.replace("|No event", "|No event|"),
        "E0518",
        "text 8 of `data-scheduler-labels` is empty",
    );
    refused(
        &AGENDA.replace("{{m.title}}</a>", "<b>{{m.title}}</b></a>"),
        "E0548",
        "a `<b>` inside the link of an event",
    );
    refused(
        &AGENDA.replace("{{m.title}}</a>", "</a>"),
        "E0548",
        "the link of an event is empty",
    );
}

const PW: &str = r#"<form lingot-action="auth_login"><label ui="label">Password <input ui="password" type="password" name="password" autocomplete="current-password" data-password-labels="Show password"></label></form>"#;

/// m9, m10 : un mot de passe n'est ni écrit dans la page, ni envoyé dans
/// une adresse, et ses textes sont des textes.
#[test]
fn a_password_is_neither_written_nor_sent_in_an_address() {
    ok(PW);
    for value in ["value=\"secret\"", "value=\"{{request.input.password}}\"", "value=\"\""] {
        refused(
            &PW.replace("name=\"password\"", &format!("name=\"password\" {value}")),
            "E0517",
            "`value` on a `ui=\"password\"`",
        );
    }
    for form in ["<form method=\"get\" action=\"/search\">", "<form>"] {
        refused(
            &PW.replace("<form lingot-action=\"auth_login\">", form),
            "E0517",
            "a `ui=\"password\"` in a form that calls no action",
        );
    }
    // Hors de tout formulaire, lié par `form` : accepté.
    ok(&PW
        .replace("<form lingot-action=\"auth_login\">", "<div>")
        .replace("</form>", "</div>"));
    let meter = PW
        .replace("current-password", "new-password")
        .replace("ui=\"password\"", "ui=\"password meter\"");
    ok(&meter.replace("\"Show password\"", "\"Show password|Weak|Medium|Strong\""));
    refused(
        &meter.replace("\"Show password\"", "\"Show password|Weak| |Strong\""),
        "E0518",
        "text 3 of `data-password-labels` is empty",
    );
    refused(
        &PW.replace("\"Show password\"", "\"{{user.name}}\""),
        "E0518",
        "`data-password-labels` reads a value of the page",
    );
    ok(&PW.replace("\"Show password\"", "\"{{t 'password.show'}}\""));
}

const OTP: &str = r#"<label ui="label">Code <input ui="inputotp" name="code" maxlength="6"></label>"#;

/// m16 : ce que Lingot pose sur un code ne se remplace pas.
#[test]
fn what_lingot_sets_on_a_one_time_code_is_not_replaced() {
    ok(OTP);
    for (attr, value) in [
        ("autocomplete", "off"),
        ("inputmode", "text"),
        ("pattern", "[a-f]*"),
        ("autocapitalize", "none"),
        ("spellcheck", "true"),
        ("autocorrect", "on"),
    ] {
        refused(
            &OTP.replace("name=\"code\"", &format!("name=\"code\" {attr}=\"{value}\"")),
            "E0517",
            &format!("`{attr}` on a `ui=\"inputotp\"`"),
        );
    }
}

const PROFILE: &str = r#"<header ui="profile"><img src="/static/c.jpg" alt="" width="800" height="200"><span ui="avatar">A</span><div><h1>Ada Lovelace</h1><p>Mathematician</p></div><div><a ui="button" href="/follow">Follow</a></div><dl><div><dt>Posts</dt><dd>128</dd></div></dl></header>"#;

/// m20 : les parties d'une bannière de profil, dans leur ordre.
#[test]
fn the_parts_of_a_profile_come_in_their_order() {
    ok(PROFILE);
    ok(&PROFILE.replace("<div><a ui=\"button\" href=\"/follow\">Follow</a></div>", ""));
    for (bad, msg) in [
        (
            PROFILE.replace(
                "<span ui=\"avatar\">A</span><div><h1>Ada Lovelace</h1><p>Mathematician</p></div>",
                "<div><h1>Ada Lovelace</h1><p>Mathematician</p></div><span ui=\"avatar\">A</span>",
            ),
            "the avatar of a `ui=\"profile\"` comes after its name",
        ),
        (
            PROFILE.replace("<dl>", "<div><p>More</p></div><dl>"),
            "a third `<div>` in a `ui=\"profile\"`",
        ),
        (
            PROFILE.replace("</dl>", "</dl><dl><div><dt>Likes</dt><dd>3</dd></div></dl>"),
            "a second `<dl>` in a `ui=\"profile\"`",
        ),
        (
            PROFILE.replace("</dl>", "</dl><div><p>After</p></div>"),
            "a `<div>` after the counters of a `ui=\"profile\"`",
        ),
        (
            PROFILE.replace("<p>Mathematician</p>", "<h2>Mathematician</h2>"),
            "a second heading in a `ui=\"profile\"`",
        ),
        (
            PROFILE.replace(
                "<dl><div><dt>Posts</dt><dd>128</dd></div></dl>",
                "<dl><dt>Posts</dt><dd>128</dd></dl>",
            ),
            "a `<dt>` right inside the `<dl>` of a `ui=\"profile\"`",
        ),
    ] {
        refused(&bad, "E0517", msg);
    }
    // Le titre est dans le premier `<div>`, pas dans celui des actions.
    let e = errs(&PROFILE.replace(
        "<div><h1>Ada Lovelace</h1><p>Mathematician</p></div><div>",
        "<div><p>Mathematician</p></div><div><h1>Ada Lovelace</h1>",
    ));
    assert!(
        e.first().is_some_and(|e| e.code == "E0517" && !e.fix.is_empty()),
        "{e:?}"
    );
}

/// M3 : des étapes dont une seule peut être la courante.
#[test]
fn steps_have_one_candidate_per_address() {
    // Des liens qui diffèrent par leur requête : une fin d'étapes, où le
    // serveur choisit la seule courante.
    let (t, e) = parse_template(
        0,
        "t.html",
        r#"<ol ui="steps"><li><a href="/order?step=1">Cart</a></li><li><a href="/order?step=2">Pay</a></li></ol>"#,
    );
    assert!(e.is_empty(), "{e:?}");
    assert_eq!(t.nodes.iter().filter(|n| matches!(n, TNode::StepsEnd)).count(), 1);
    // Deux étapes vers la même adresse : décidable ici, refusé.
    refused(
        r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li><a href="/cart">Pay</a></li></ol>"#,
        "E0517",
        "two steps link to `/cart`",
    );
    refused(
        r#"<ol ui="steps"><li><a href="/order?step=1">Cart</a></li><li><a href="/order?step=1">Pay</a></li></ol>"#,
        "E0517",
        "two steps link to `/order?step=1`",
    );
    // Rapport n° 65, N1 (changement délibéré du 12 décembre 2026) : une
    // étape sans lien parmi des liens était refusée (« 1 of the 3 steps is
    // a link »). C'est la forme d'un parcours dont les étapes à venir ne
    // sont pas encore atteignables : elle est admise, et la page servie
    // marque son lien.
    ok(r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li>Pay</li><li>Done</li></ol>"#);
    // Aucun lien vers une page de l'application.
    refused(
        r#"<ol ui="steps"><li><a href="https://example.com/a">Cart</a></li><li><a href="https://example.com/b">Pay</a></li></ol>"#,
        "E0517",
        "no step links to a page of the application",
    );
    // Une étape courante écrite : rien à choisir, rien de refusé.
    ok(r#"<ol ui="steps"><li><a href="/cart">Cart</a></li><li aria-current="step">Pay</li><li>Done</li></ol>"#);
}

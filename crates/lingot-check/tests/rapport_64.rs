//! Rapport du testeur n° 64 (12 décembre 2026), tranche 6 des composants :
//! ce que `lingot check` vérifie contre le schéma, et ce que la feuille
//! n'emporte plus.

use lingot_check::{Checked, SourceSet, check};

const TOML: &str =
    "name = \"plan\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table meetings (id id primary key, title text not null, starts_at timestamp not null, seats int not null);
view agenda() as
  select m.id, m.title, m.starts_at, m.seats from meetings m
  order by m.starts_at, m.id limit 200
  scan (meetings);
policy agenda: public;
action confirm(code text) as
begin
  check length(:code) = 6 and only(:code, '0123456789') else 'code_format';
end;
policy confirm: public;
action count(code int) as
begin
  check :code > 0 else 'code_format';
end;
policy count: public;
action choose(password text) as
begin
  check length(:password) >= 8 else 'password_length';
end;
policy choose: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (day date = null, view text = null)
  load meetings = agenda()
  render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Plan</title></head><body>{{> content}}</body></html>";

fn run(home: &str) -> Checked {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), "<h1>In</h1>".into()),
        ],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
    }
    res
}

fn code(action: &str, extra: &str) -> String {
    format!(
        "<h1>Code</h1><form lingot-action=\"{action}\"><label ui=\"label\">Code <input ui=\"inputotp\" name=\"code\" maxlength=\"6\"></label>{extra}<button ui=\"button\">Go</button></form>"
    )
}

/// m5 : la correction d'un `data-category` mal typé parle de lui.
#[test]
fn the_fix_of_a_category_speaks_of_the_category() {
    let res = run("<h1>Agenda</h1>
<div ui=\"scheduler\" lang=\"en\" aria-label=\"Agenda\" data-scheduler-date=\"{{params.day}}\" data-scheduler-view=\"{{params.view}}\" data-scheduler-labels=\"Previous|Next|Today|Day|Week|Month|No event\">
{{#each meetings.rows as m}}<a href=\"/\" data-start=\"{{m.starts_at}}\" data-category=\"{{m.seats}}\">{{m.title}}</a>{{/each}}
</div>");
    let e = &res.errors[0];
    assert_eq!(
        (e.code, e.message.as_str()),
        (
            "E0548",
            "`data-category` reads `m.seats`, which is not a `text` nor an `enum`"
        )
    );
    assert!(
        e.fix.contains("data-category") && !e.fix.contains("data-start"),
        "{}",
        e.fix
    );
}

/// m16, m17 : un code part vers un paramètre `text`, et il est secret.
#[test]
fn a_one_time_code_goes_to_a_text_parameter_and_is_secret() {
    let res = run(&code("count", ""));
    let e = res.errors.first().expect("an `int` parameter loses the leading zeros");
    assert_eq!(
        (e.code, e.message.as_str()),
        (
            "E0517",
            "a `ui=\"inputotp\"` sends its code to parameter `code` of action `count`, which is not `text`"
        )
    );
    let res = run(&code("confirm", ""));
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let p = res.program.unwrap();
    let a = p.actions.iter().find(|a| a.name == "confirm").unwrap();
    assert_eq!(
        a.secrets,
        [0],
        "the code is kept out of the error cookie and of the log"
    );
    // Secret, il ne se réécrit pas dans la page.
    let res = run(&code("confirm", "<p>{{request.input.code}}</p>"));
    assert_eq!(res.errors.first().map(|e| e.code), Some("E0505"), "{:?}", res.errors);
}

fn sheet(home: &str) -> String {
    let res = run(home);
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    String::from_utf8(res.program.unwrap().stylesheet.unwrap().css.to_vec()).unwrap()
}

fn password(options: &str, labels: &str, auto: &str) -> String {
    format!(
        "<h1>Key</h1><form lingot-action=\"choose\"><label ui=\"label\">Password <input ui=\"password{options}\" type=\"password\" name=\"password\" autocomplete=\"{auto}\" data-password-labels=\"{labels}\"></label><button ui=\"button\">Go</button></form>"
    )
}

/// Budget : la jauge n'entre dans la feuille qu'avec `meter`.
#[test]
fn the_meter_of_a_password_weighs_only_when_asked() {
    let plain = sheet(&password("", "Show password", "current-password"));
    assert!(plain.contains(".ui-password-toggle"), "the button stays");
    for class in [
        "ui-password-strength",
        "ui-password-weak",
        "ui-password-strong",
        "ui-password-fluid",
    ] {
        assert!(!plain.contains(class), "{class} without `meter`");
    }
    let meter = sheet(&password(" meter", "Show password|Weak|Medium|Strong", "new-password"));
    for class in [
        "ui-password-strength",
        "ui-password-weak",
        "ui-password-medium",
        "ui-password-strong",
    ] {
        assert!(meter.contains(class), "{class} with `meter`");
    }
    assert!(meter.len() > plain.len());
}

/// Budget : une variante composée d'un bouton (`outlined danger`) n'entre
/// que si un bouton de l'application porte les deux.
#[test]
fn a_combined_button_variant_weighs_only_when_one_button_carries_it() {
    let apart = sheet(
        "<h1>B</h1><p><a ui=\"button outlined\" href=\"/\">A</a> <a ui=\"button danger\" href=\"/\">B</a> <a ui=\"button text secondary\" href=\"/\">C</a></p>",
    );
    assert!(apart.contains(".ui-button-outlined") && apart.contains(".ui-button-danger"));
    assert!(apart.contains(".ui-button-text.ui-button-secondary"));
    assert!(
        !apart.contains(".ui-button-outlined.ui-button-danger"),
        "no button is both"
    );
    assert!(!apart.contains(".ui-button-text.ui-button-danger"));
    let both = sheet("<h1>B</h1><p><a ui=\"button outlined danger\" href=\"/\">A</a></p>");
    assert!(both.contains(".ui-button-outlined.ui-button-danger"));
}

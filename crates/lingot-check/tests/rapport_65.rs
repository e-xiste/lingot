//! Rapport du testeur n° 65 (12 décembre 2026) : ce que `lingot check` juge
//! avec les pages et les formulaires de l'application. Des étapes dont
//! aucun lien ne mène à une page (n8), un mot de passe ou un code écrit
//! hors de tout formulaire d'action (n11), et la valeur d'un champ de date
//! selon le type de ce qu'elle lit (N4).

use lingot_check::ir::{FmtOp, InputKind, Op};
use lingot_check::{Checked, SourceSet, check};

const TOML: &str =
    "name = \"plan\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
table meetings (id id primary key, title text not null, starts_at timestamp not null, day date not null);
view agenda() as
  select m.id, m.title, m.starts_at, m.day from meetings m
  order by m.starts_at, m.id limit 200
  scan (meetings);
policy agenda: public;
action confirm(code text) as
begin
  check length(:code) = 6 and only(:code, '0123456789') else 'code_format';
end;
policy confirm: public;
action choose(password text) as
begin
  check length(:password) >= 8 else 'password_length';
end;
policy choose: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (code int = null, at timestamp = null)
  load meetings = agenda()
  render \"home.html\" layout \"base.html\";
page \"/cart\" () render \"login.html\" layout \"base.html\";
page \"/order/{id}\" (id id) render \"login.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Plan</title></head><body>{{> content}}</body></html>";

fn run_with(home: &str, partial: Option<&str>) -> Checked {
    let mut templates = vec![
        ("base.html".to_string(), BASE.to_string()),
        ("home.html".to_string(), home.to_string()),
        ("login.html".to_string(), "<h1>In</h1>".to_string()),
    ];
    if let Some(p) = partial {
        templates.push(("_field.html".to_string(), p.to_string()));
    }
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates,
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
    }
    res
}

fn run(home: &str) -> Checked {
    run_with(home, None)
}

fn first(res: &Checked) -> (&str, &str) {
    let e = res.errors.first().expect("an error");
    (e.code, e.message.as_str())
}

/// n8 : des liens qui ne mènent à aucune page de l'application ne
/// marqueraient jamais d'étape ; un seul qui y mène suffit.
#[test]
fn steps_link_to_a_declared_page() {
    for dead in [
        "<h1>S</h1><ol ui=\"steps\"><li><a href=\"/zz\">A</a></li><li><a href=\"/yy\">B</a></li></ol>",
        "<h1>S</h1><ol ui=\"steps\"><li><a href=\"/cart/\">A</a></li><li>B</li></ol>",
        "<h1>S</h1><ol ui=\"steps\"><li><a href=\"/zz\">A</a></li><li><a href=\"https://example.com/b\">B</a></li></ol>",
    ] {
        let res = run(dead);
        assert_eq!(
            first(&res),
            ("E0517", "no step links to a page of the application"),
            "{dead}"
        );
        assert!(res.errors[0].fix.contains("declared page"), "{}", res.errors[0].fix);
    }
    for live in [
        "<h1>S</h1><ol ui=\"steps\"><li><a href=\"/cart\">A</a></li><li><a href=\"/zz\">B</a></li><li>C</li></ol>",
        "<h1>S</h1><ol ui=\"steps\"><li><a href=\"/\">A</a></li><li><a href=\"/order/7?x=1\">B</a></li></ol>",
        "<h1>S</h1><ol ui=\"steps\">{{#each meetings.rows as m}}<li><a href=\"/order/{{m.id}}\">{{m.title}}</a></li>{{/each}}</ol>",
        "<h1>S</h1><ol ui=\"steps\"><li><a href=\"/zz\">A</a></li><li aria-current=\"step\">B</li></ol>",
    ] {
        let res = run(live);
        assert!(res.errors.is_empty(), "{live}: {:?}", res.errors);
    }
}

/// n11 : un mot de passe ou un code écrit dans une page hors de tout
/// formulaire d'action ; dans un gabarit inclus, il est jugé avec le
/// formulaire qui l'inclut.
#[test]
fn a_password_or_a_code_is_sent_by_an_action_form() {
    let otp = "<label ui=\"label\">Code <input ui=\"inputotp\" name=\"code\" maxlength=\"6\"></label>";
    let pw = "<label ui=\"label\">Password <input ui=\"password\" type=\"password\" name=\"password\" autocomplete=\"new-password\" data-password-labels=\"Show the password\"></label>";
    for (html, comp) in [
        (format!("<h1>C</h1>{otp}"), "inputotp"),
        (
            format!("<h1>C</h1><form method=\"get\" action=\"/\">{otp}<button ui=\"button\">Go</button></form>"),
            "inputotp",
        ),
        (format!("<h1>C</h1>{pw}"), "password"),
    ] {
        let res = run(&html);
        assert_eq!(
            first(&res),
            (
                "E0517",
                format!("a `ui=\"{comp}\"` outside a `lingot-action` form").as_str()
            ),
            "{html}"
        );
    }
    let form = |action: &str, inner: &str| {
        format!("<h1>C</h1><form lingot-action=\"{action}\">{inner}<button ui=\"button\">Go</button></form>")
    };
    for (html, partial) in [
        (form("confirm", otp), None),
        (form("choose", pw), None),
        (form("confirm", "{{> field}}"), Some(otp)),
        (form("choose", "{{> field}}"), Some(pw)),
        // Lié par `form="id"` depuis l'extérieur du formulaire.
        (
            format!(
                "<h1>C</h1><form id=\"f\" lingot-action=\"confirm\"><button ui=\"button\">Go</button></form>{}",
                otp.replace(" name=", " form=\"f\" name=")
            ),
            None,
        ),
    ] {
        let res = run_with(&html, partial);
        assert!(res.errors.is_empty(), "{html}: {:?}", res.errors);
    }
}

fn has(ops: &[Op], want: &dyn Fn(&Op) -> bool) -> bool {
    ops.iter().any(|op| {
        want(op)
            || match op {
                Op::If { then, els, .. } => has(then, want) || has(els, want),
                Op::Each { body, els, .. } => has(body, want) || has(els, want),
                _ => false,
            }
    })
}

/// N4 : un `timestamp` change de forme dans un champ de date ou d'heure ;
/// une `date` et un texte s'écrivent tels quels.
#[test]
fn only_a_timestamp_is_rewritten_in_a_date_or_time_field() {
    let res = run("<h1>E</h1><label>A <input type=\"datetime-local\" value=\"{{params.at}}\"></label>
{{#each meetings.rows as m}}<label>B <input type=\"date\" value=\"{{m.starts_at}}\"></label><label>C <input type=\"date\" value=\"{{m.day}}\"></label><label>D <input type=\"time\" value=\"{{m.title}}\"></label>{{/each}}");
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let program = res.program.unwrap();
    let page = program.pages.iter().find(|p| p.path == "/").unwrap();
    let count = |kind: InputKind| {
        let mut n = 0;
        fn walk(ops: &[Op], kind: InputKind, n: &mut usize) {
            for op in ops {
                match op {
                    Op::Fmt {
                        kind: FmtOp::Input(k), ..
                    } if *k == kind => *n += 1,
                    Op::If { then, els, .. } => {
                        walk(then, kind, n);
                        walk(els, kind, n);
                    }
                    Op::Each { body, els, .. } => {
                        walk(body, kind, n);
                        walk(els, kind, n);
                    }
                    _ => {}
                }
            }
        }
        walk(&page.template, kind, &mut n);
        n
    };
    assert_eq!(
        (
            count(InputKind::DateTime),
            count(InputKind::Date),
            count(InputKind::Time)
        ),
        (1, 1, 0)
    );
    assert!(has(&page.template, &|op| matches!(op, Op::Out { .. })));
}

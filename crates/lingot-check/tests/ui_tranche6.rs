//! Composants d'interface, tranche 6 (12 décembre 2026) : ce que `lingot
//! check` vérifie d'un agenda et d'une note contre le schéma et la page, et
//! le poids des cinq composants.

use lingot_check::{Checked, SourceSet, check};
use lingot_ui::components::expand;
use lingot_ui::sheet::{Config, Usage, build};
use lingot_ui::theme::{Mode, THEMES};

const TOML: &str =
    "name = \"plan\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
enum kind ('call', 'visit');
table meetings (id id primary key, title text not null, starts_at timestamp not null, ends_at timestamp,
  on_day date not null, kind kind not null, seats int not null, score decimal(1) not null);
view agenda() as
  select m.id, m.title, m.starts_at, m.ends_at, m.on_day, m.kind, m.seats, m.score from meetings m
  order by m.starts_at, m.id limit 200
  scan (meetings);
policy agenda: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" (day date = null, view text = null, n int = null)
  load meetings = agenda()
  render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Plan</title></head><body>{{> content}}</body></html>";

const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"password\" type=\"password\" name=\"password\" autocomplete=\"current-password\" data-password-labels=\"Show password\"></label><button ui=\"button\">Go</button></form>";

const AGENDA: &str = "<h1>Agenda</h1>
<div ui=\"scheduler\" lang=\"en\" aria-label=\"Agenda\" data-scheduler-date=\"{{params.day}}\" data-scheduler-view=\"{{params.view}}\" data-scheduler-labels=\"Previous|Next|Today|Day|Week|Month|No event\">
{{#each meetings.rows as m}}<a href=\"/?n={{m.seats}}\" data-start=\"{{m.starts_at}}\" data-end=\"{{m.ends_at}}\" data-category=\"{{m.kind}}\">{{m.title}}</a>{{/each}}
</div>";

fn run_with(toml: &str, home: &str) -> Checked {
    let res = check(&SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        ..Default::default()
    });
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
        assert!(e.line > 0, "error without position: {e:?}");
    }
    res
}

fn run(home: &str) -> Checked {
    run_with(TOML, home)
}

fn refused(home: &str, code: &str, msg: &str) {
    let res = run(home);
    let e = res.errors.first().unwrap_or_else(|| panic!("no error for {home}"));
    assert_eq!((e.code, e.message.as_str()), (code, msg), "{:?}", res.errors);
}

/// Les opérations de la page `/`, écrites comme `{:?}` les montre.
fn ops(res: &Checked) -> String {
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let p = res.program.as_ref().unwrap();
    let page = p.pages.iter().find(|pg| pg.path == "/").unwrap();
    format!("{:?}", page.template)
}

#[test]
fn an_agenda_compiles_to_one_operation_and_no_script() {
    let res = run(AGENDA);
    let ops = ops(&res);
    assert_eq!(ops.matches("Scheduler(SchedulerOp").count(), 1, "{ops}");
    for part in [
        "default_view: 1",
        "sunday: false",
        "locale: Some(0)",
        "\"day\"))",
        "\"view\"))",
        "end: Some((",
        "category: Some(",
    ] {
        assert!(ops.contains(part), "{part} in {ops}");
    }
    let p = res.program.as_ref().unwrap();
    let sheet = p.stylesheet.as_ref().unwrap();
    let css = String::from_utf8_lossy(&sheet.css);
    // Les classes que le serveur écrit sont dans la feuille.
    for class in [
        ".ui-scheduler-event",
        ".ui-scheduler-today",
        ".ui-scheduler-c3",
        ".ui-scheduler-wide",
    ] {
        assert!(css.contains(class), "{class}");
    }
    // Le mot de passe de la page de connexion appelle son module, l'agenda
    // aucun.
    let names: Vec<&str> = sheet.scripts.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["password"]);
    // Un jour entier : une colonne `date`, sans fin ni catégorie.
    let day = ops_of(&run(&AGENDA
        .replace("{{m.starts_at}}", "{{m.on_day}}")
        .replace(" data-end=\"{{m.ends_at}}\"", "")
        .replace(" data-category=\"{{m.kind}}\"", "")
        .replace("\"scheduler\"", "\"scheduler month sunday\"")));
    for part in [
        "default_view: 2",
        "sunday: true",
        "end: None",
        "category: None",
        ", true)",
    ] {
        assert!(day.contains(part), "{part} in {day}");
    }
}

fn ops_of(res: &Checked) -> String {
    ops(res)
}

#[test]
fn an_agenda_reads_typed_values_and_declared_parameters() {
    refused(
        &AGENDA.replace("{{m.starts_at}}", "{{m.title}}"),
        "E0548",
        "`data-start` reads `m.title`, which is not a `timestamp` nor a `date`",
    );
    refused(
        &AGENDA.replace("{{m.ends_at}}", "{{m.seats}}"),
        "E0548",
        "`data-end` reads `m.seats`, which is not a `timestamp` nor a `date`",
    );
    refused(
        &AGENDA.replace("{{m.kind}}", "{{m.seats}}"),
        "E0548",
        "`data-category` reads `m.seats`, which is not a `text` nor an `enum`",
    );
    refused(
        &AGENDA.replace("{{params.day}}", "{{params.view}}"),
        "E0548",
        "`params.view` of an agenda is not a `date` parameter of the page",
    );
    refused(
        &AGENDA.replace("{{params.view}}", "{{params.n}}"),
        "E0548",
        "`params.n` of an agenda is not a `text` parameter of the page",
    );
    refused(
        &AGENDA.replace("lang=\"en\"", "lang=\"xx\""),
        "E0548",
        "`lang=\"xx\"` on an agenda names an unknown language",
    );
    refused(
        &AGENDA.replace(" lang=\"en\"", ""),
        "E0548",
        "a `ui=\"scheduler\"` has no language: the application declares no `[i18n]`",
    );
    let res = run(&AGENDA.replace("meetings.rows as m", "meetings.missing as m"));
    assert!(!res.errors.is_empty());
    let res = run(&AGENDA.replace("{{m.title}}</a>", "{{m.nothing}}</a>"));
    assert_eq!(res.errors[0].code, "E0505", "{:?}", res.errors);
    // Une option inconnue : le plus proche voisin.
    let res = run(&AGENDA.replace("ui=\"scheduler\"", "ui=\"scheduler weak\""));
    assert_eq!(res.errors[0].code, "E0517", "{:?}", res.errors);
    assert!(res.errors[0].fix.contains("week"), "{}", res.errors[0].fix);
}

#[test]
fn a_read_rating_takes_a_number_of_the_page() {
    let stars = |v: &str| {
        format!(
            "<h1>R</h1>{{{{#each meetings.rows as m}}}}<span ui=\"rating\" aria-label=\"{{{{m.title}}}}\" data-rating=\"{{{{{v}}}}}\"></span>{{{{/each}}}}"
        )
    };
    let int = ops(&run(&stars("m.seats")));
    assert!(int.contains("Stars {") && int.contains("scale: 0"), "{int}");
    let dec = ops(&run(&stars("m.score")));
    assert!(dec.contains("Stars {") && dec.contains("scale: 1"), "{dec}");
    refused(
        &stars("m.title"),
        "E0517",
        "`data-rating` reads `m.title`, which is not a number",
    );
}

fn usage(names: &[(&str, &str, Option<&str>)]) -> Usage {
    let mut u = Usage::default();
    for (n, el, ty) in names {
        let e = expand(n, el, *ty).unwrap_or_else(|e| panic!("{n}: {e:?}"));
        u.components.insert(e.component.to_string());
        u.classes.extend(e.classes.iter().map(|c| c.to_string()));
        if e.component == "scheduler" {
            u.classes
                .extend(lingot_ui::components::SCHEDULER_CLASSES.iter().map(|c| c.to_string()));
        }
        // Les classes que le module du composant crée dans la page.
        for m in lingot_ui::scripts::MODULES {
            if e.classes.contains(&m.class) {
                u.classes.extend(m.classes.iter().map(|c| c.to_string()));
            }
        }
    }
    u
}

fn sheet(u: &Usage, theme: &str) -> String {
    let cfg = Config {
        theme: theme.into(),
        primary: "indigo".into(),
        mode: Mode::Auto,
    };
    build(&cfg, u).unwrap_or_else(|e| panic!("{theme}: {e}")).css
}

const T6: [(&str, &str, Option<&str>); 6] = [
    ("password meter", "input", Some("password")),
    ("inputotp", "input", None),
    ("rating", "fieldset", None),
    ("rating", "span", None),
    ("scheduler", "div", None),
    ("profile", "header", None),
];

#[test]
fn a_component_of_tranche_6_brings_its_rules_only_when_used() {
    let none = sheet(&usage(&[("button", "button", None)]), "aura");
    for n in ["password", "inputotp", "rating", "scheduler", "profile"] {
        assert!(!none.contains(&format!(".ui-{n}")), "{n} without use");
    }
    for (n, el, ty) in T6 {
        for theme in THEMES {
            let one = sheet(&usage(&[(n, el, ty)]), theme);
            let class = format!(".ui-{}", n.split(' ').next().unwrap());
            assert!(one.contains(&class), "{n} used in {theme}, no rule");
            assert!(!one.contains("dt("), "{n} in {theme}: a token left unresolved");
        }
    }
    // Les étoiles à lire n'arrivent qu'avec une note à lire.
    let choose = sheet(&usage(&[("rating", "fieldset", None)]), "aura");
    assert!(!choose.contains("ui-rating-read"));
}

/// Le poids de chacun, pris seul sur une page qui a déjà un champ, avec ce
/// que son module et le serveur écrivent : la mesure d'une vraie page.
#[test]
fn each_of_the_five_weighs_what_the_decision_says() {
    let gz = |s: &str| lingot_ui::gzip::gzip(s.as_bytes()).len();
    let base = gz(&sheet(&usage(&[("input", "input", None)]), "aura"));
    for (name, uses, max) in [
        ("password", &T6[0..1], 700),
        ("inputotp", &T6[1..2], 600),
        // Rapport n° 65 (12 décembre 2026), changement délibéré : 700
        // avant. Le contour de l'étoile vide est un second tracé, à choisir
        // comme à lire.
        ("rating", &T6[2..4], 950),
        ("scheduler", &T6[4..5], 2_100),
        ("profile", &T6[5..6], 500),
    ] {
        let mut with_input = vec![("input", "input", None)];
        with_input.extend_from_slice(uses);
        let cost = gz(&sheet(&usage(&with_input), "aura")) - base;
        let js = lingot_ui::scripts::MODULES
            .iter()
            .find(|m| m.name == name)
            .map_or(0, |m| lingot_ui::gzip::gzip(m.js.as_bytes()).len());
        eprintln!("{name}: {cost} B gzip of CSS, {js} B gzip of JavaScript");
        assert!(cost <= max, "{name}: {cost} B gzip of CSS, over {max}");
        // Rapport n° 65 (12 décembre 2026), changement délibéré : 1 300
        // avant. La jauge d'un mot de passe ne compte plus les suites
        // (`1234`, `abcd`, une rangée de clavier), le code lit les chiffres
        // de toute écriture.
        assert!(js <= 1_450, "{name}: {js} B gzip of JavaScript");
    }
}

#[test]
fn the_five_components_weigh_little_in_every_theme() {
    let u = usage(&T6);
    let gz = |s: &str| lingot_ui::gzip::gzip(s.as_bytes()).len();
    for theme in THEMES {
        let base = sheet(&usage(&[("input", "input", None)]), theme);
        let all = sheet(&u, theme);
        let (raw, zipped) = (all.len() - base.len(), gz(&all) - gz(&base));
        eprintln!("{theme}: +{raw} B, +{zipped} B gzip");
        // Rapport n° 65 (12 décembre 2026), changement délibéré : 3 600
        // avant. Une étoile vide est un contour, tracé en plus de l'étoile
        // pleine : la forme distingue une note, pas la seule teinte.
        assert!(zipped < 3_800, "{theme}: +{zipped} B gzip");
    }
}

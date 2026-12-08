//! Rétention d'un historique (8 décembre 2026) :
//! `table t (...) with history keep <n> days;`. Seule l'unité `days` (ou
//! `day`) est admise, de 1 à 36 500 ; toute autre forme est refusée avec sa
//! position et une correction qui compile.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"keep\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/k.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const UNITS: &str = "
action add(title text) as begin insert into notes (title) values (:title); end;
policy add: operator;
page \"/login\" () render \"login.html\";
";

fn app(table: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{table}\n{UNITS}"))],
        templates: vec![("login.html".to_string(), "<p>login</p>".to_string())],
        ..Default::default()
    }
}

fn table(with: &str) -> String {
    format!("table notes (\n  id id primary key,\n  title text not null\n) {with};")
}

#[track_caller]
fn keep_of(with: &str) -> Option<u32> {
    let res = check(&app(&table(with)));
    assert!(res.errors.is_empty(), "{with}\n{:#?}", res.errors);
    let p = res.program.unwrap();
    let h = p.schema.table("history(notes)").expect("history(notes)");
    assert_eq!(p.schema.tables[p.schema.table("notes").unwrap()].keep_days, None);
    p.schema.tables[h].keep_days
}

/// Refusée sous `code` ; rend le diagnostic, après avoir vérifié qu'il a une
/// position et une correction.
#[track_caller]
fn refused(with: &str, code: &str, part: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(&table(with)));
    assert!(res.program.is_none(), "{with}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0 && e.column > 0, "{e:?}");
    }
    res.errors
        .iter()
        .find(|e| e.code == code && e.message.contains(part))
        .unwrap_or_else(|| panic!("{code} {part}\n{with}\n{:#?}", res.errors))
        .clone()
}

/// La table que propose la correction (entre `` `table `` et `;`), qui doit
/// compiler.
#[track_caller]
fn fix_compiles(d: &lingot_syntax::Diagnostic) -> Option<u32> {
    let start = d.fix.find("`table notes (...) ").unwrap_or_else(|| panic!("{}", d.fix)) + "`table notes (...) ".len();
    let end = d.fix[start..].find(";`").unwrap() + start;
    keep_of(&d.fix[start..end])
}

#[test]
fn a_retention_in_days_is_kept_on_the_history_table() {
    assert_eq!(keep_of("with history"), None);
    assert_eq!(keep_of("with history keep 90 days"), Some(90));
    assert_eq!(keep_of("with history keep 1 day"), Some(1));
    assert_eq!(keep_of("with history keep 1 days"), Some(1));
    assert_eq!(keep_of("with history keep 36500 days"), Some(36_500));
    // Les mots-clés suivent la règle de casse des autres.
    assert_eq!(keep_of("with history keep 30 days"), Some(30));
}

#[test]
fn a_retention_does_not_change_the_fingerprint_of_the_tables() {
    let fp = |with: &str| {
        let p = check(&app(&table(with))).program.unwrap();
        p.schema.fingerprint()
    };
    // La rétention est dans le modèle enregistré (`migrate`), pas dans les
    // arbres ni les index : `keep` ne réécrit rien.
    assert_eq!(fp("with history"), fp("with history keep 90 days"));
}

#[test]
fn zero_and_too_long_are_refused_with_a_fix() {
    let d = refused("with history keep 0 days", "E0224", "would be kept 0 days");
    assert!(d.fix.contains("keep 1 day"), "{}", d.fix);
    assert_eq!((d.line, d.column), (4, 16), "{d:?}");

    let d = refused(
        "with history keep 36501 days",
        "E0224",
        "more than the limit of 36500 days",
    );
    assert!(d.fix.contains("keep 36500 days"), "{}", d.fix);
    assert!(d.fix.contains("`table notes (...) with history;`"), "{}", d.fix);
    assert_eq!(fix_compiles(&d), None);

    // Un nombre qui ne tient dans aucun entier : la même erreur.
    refused(
        "with history keep 99999999999999999999999 days",
        "E0224",
        "more than the limit",
    );
}

#[test]
fn other_units_are_refused_and_converted_to_days() {
    for (with, days) in [
        ("with history keep 2 weeks", 14),
        ("with history keep 1 week", 7),
        ("with history keep 3 months", 90),
        ("with history keep 1 year", 365),
        ("with history keep 36 hours", 2),
        ("with history keep 1 hour", 1),
        ("with history keep 90 minutes", 1),
        ("with history keep 30 seconds", 1),
    ] {
        let d = refused(with, "E0224", "counted in days");
        assert_eq!(d.column as usize, with.rfind(" ").unwrap() + 4, "{with} {d:?}");
        assert_eq!(fix_compiles(&d), Some(days), "{with}: {}", d.fix);
    }
}

#[test]
fn a_count_of_versions_is_refused() {
    for unit in ["versions", "version", "entries", "rows"] {
        let d = refused(
            &format!("with history keep 100 {unit}"),
            "E0224",
            "kept by age, not by a number",
        );
        assert_eq!(fix_compiles(&d), Some(90), "{}", d.fix);
    }
}

#[test]
fn an_unknown_unit_is_refused() {
    let d = refused("with history keep 90 dayz", "E0224", "unknown unit `dayz`");
    assert_eq!(fix_compiles(&d), Some(90), "{}", d.fix);
    refused("with history keep 10 fortnights", "E0224", "unknown unit `fortnights`");
}

#[test]
fn malformed_retentions_are_syntax_errors_with_a_fix() {
    for (with, part) in [
        ("with history keep days", "expected a whole number of days"),
        ("with history keep -5 days", "expected a whole number of days"),
        ("with history keep 1.5 days", "expected a whole number of days"),
        ("with history keep '90 days'", "expected a whole number of days"),
        ("with history keep 90", "expected a unit"),
    ] {
        let d = refused(with, "E0101", part);
        assert!(d.fix.contains("with history keep 90 days"), "{with}: {}", d.fix);
    }
    // `keep` sans historique : rien ne l'attend après la table.
    refused("keep 90 days", "E0101", "");
    // Deux rétentions.
    refused("with history keep 90 days keep 30 days", "E0101", "");
}

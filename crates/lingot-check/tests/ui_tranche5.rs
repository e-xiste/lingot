//! Composants d'interface, tranche 5 (10 décembre 2026) : la feuille ne
//! porte les règles d'un composant que s'il est employé, et les vingt
//! composants pèsent peu.

use lingot_ui::components::expand;
use lingot_ui::sheet::{Config, Usage, build};
use lingot_ui::theme::{Mode, THEMES};

const T5: [(&str, &str); 20] = [
    ("divider", "hr"),
    ("fieldset", "fieldset"),
    ("panel", "section"),
    ("chip", "span"),
    ("inputgroup", "div"),
    ("iconfield", "span"),
    ("floatlabel", "label"),
    ("iftalabel", "label"),
    ("slider", "input"),
    ("selectbutton", "fieldset"),
    ("togglebutton", "label"),
    ("listbox", "select"),
    ("timeline", "ol"),
    ("buttongroup", "div"),
    ("overlaybadge", "span"),
    ("scrolltop", "a"),
    ("scrollpanel", "div"),
    ("toolbar", "div"),
    ("carousel", "ul"),
    ("tree", "ul"),
];

fn usage(names: &[(&str, &str)]) -> Usage {
    let mut u = Usage::default();
    for (n, el) in names {
        let ty = (*n == "slider").then_some("range");
        let e = expand(n, el, ty).unwrap_or_else(|e| panic!("{n}: {e:?}"));
        u.components.insert(e.component.to_string());
        u.classes.extend(e.classes.iter().map(|c| c.to_string()));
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

#[test]
fn a_component_brings_its_rules_only_when_used() {
    let none = sheet(&usage(&[("button", "button")]), "aura");
    for (n, _) in T5 {
        assert!(!none.contains(&format!(".ui-{n}")), "{n} without use");
    }
    for (n, el) in T5 {
        let one = sheet(&usage(&[(n, el)]), "aura");
        assert!(one.contains(&format!(".ui-{n}")), "{n} used, no rule");
        assert!(!one.contains("dt("), "{n}: a token left unresolved");
    }
    // Le tableau empilé n'arrive qu'avec son option.
    let plain = sheet(&usage(&[("datatable", "table")]), "aura");
    assert!(!plain.contains("ui-datatable-stack"));
    let stack = sheet(&usage(&[("datatable stack", "table")]), "aura");
    assert!(stack.contains("ui-datatable-stack") && stack.contains("attr(data-label)"));
}

#[test]
fn the_twenty_components_weigh_little_in_every_theme() {
    let u = usage(&T5);
    for theme in THEMES {
        let base = sheet(&Usage::default(), theme);
        let all = sheet(&u, theme);
        let gz = |s: &str| lingot_ui::gzip::gzip(s.as_bytes()).len();
        let (raw, zipped) = (all.len() - base.len(), gz(&all) - gz(&base));
        eprintln!("{theme}: +{raw} B, +{zipped} B gzip");
        assert!(raw < 24_000, "{theme}: +{raw} B");
        assert!(zipped < 5_000, "{theme}: +{zipped} B gzip");
    }
}

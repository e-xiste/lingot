//! Composants d'interface, tranche 2 (9 décembre 2026) : le module de la
//! liste filtrée est retenu par la vérification, compté par page et borné
//! par `max_js_bytes` (E0521).

use lingot_check::{Checked, SourceSet, check};

const TOML: &str =
    "name = \"shop\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[ui]\nprimary = \"indigo\"\n";

const SOURCE: &str = "
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Shop</title></head><body>{{> content}}</body></html>";
const LOGIN: &str = "<h1>In</h1><form lingot-action=\"auth_login\"><label ui=\"label\">Email <input ui=\"input\" name=\"email\"></label><label ui=\"label\">Password <input ui=\"input\" type=\"password\" name=\"password\"></label><button ui=\"button\">Go</button></form>";
const FILTERED: &str = "<h1>Shop</h1><label ui=\"label\">Country <select ui=\"select filter\" name=\"country\"><option>France</option></select></label>";
const PLAIN: &str = "<h1>Shop</h1><label ui=\"label\">Country <select ui=\"select\" name=\"country\"><option>France</option></select></label>";

fn run(toml: &str, home: &str) -> Checked {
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
    }
    res
}

#[test]
fn the_filtered_list_brings_its_module_and_its_classes() {
    let res = run(TOML, FILTERED);
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let sheet = res.program.unwrap().stylesheet.unwrap();
    assert_eq!(sheet.scripts.len(), 1);
    let s = &sheet.scripts[0];
    assert_eq!(s.name, "combobox");
    assert!(s.path.starts_with("/_lingot/ui/combobox.") && s.path.ends_with(".js"));
    assert!(s.gzip.len() < s.js.len());
    for class in [".ui-combobox-list", ".ui-combobox-option", ".ui-inputtext"] {
        assert!(String::from_utf8_lossy(&sheet.css).contains(class), "{class}");
    }
    let (page, raw, gz) = sheet.heaviest_page_js.unwrap();
    assert_eq!(page, "/");
    assert_eq!((raw, gz), (s.js.len(), s.gzip.len()));

    // Sans `filter`, aucun module ni classe du module.
    let sheet = run(TOML, PLAIN).program.unwrap().stylesheet.unwrap();
    assert!(sheet.scripts.is_empty() && sheet.heaviest_page_js.is_none());
    assert!(!String::from_utf8_lossy(&sheet.css).contains(".ui-combobox"));
}

#[test]
fn a_page_over_the_javascript_budget_is_refused() {
    let res = run(&format!("{TOML}max_js_bytes = 1000\n"), FILTERED);
    let e = res
        .errors
        .iter()
        .find(|e| e.code == "E0521" && e.message.contains("JavaScript"))
        .unwrap_or_else(|| panic!("{:#?}", res.errors));
    assert!(e.message.starts_with("page \"/\" loads "), "{}", e.message);
    assert!(
        e.message.contains("(combobox), over the budget of 1000 bytes"),
        "{}",
        e.message
    );
    assert!(e.fix.contains("max_js_bytes"));
    let res = run(&format!("{TOML}max_js_gzip_bytes = 1000\n"), FILTERED);
    assert!(
        res.errors
            .iter()
            .any(|e| e.code == "E0521" && e.message.contains("bytes compressed of JavaScript"))
    );
    // La page sans liste filtrée n'est pas comptée.
    assert!(run(&format!("{TOML}max_js_bytes = 1000\n"), PLAIN).errors.is_empty());
}

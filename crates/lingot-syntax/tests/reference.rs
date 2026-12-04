//! La Todo de référence s'analyse sans erreur (critère du jalon 2).

use lingot_syntax::{parse_source, parse_template};
use std::path::PathBuf;

fn app_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/todo/app")
}

#[test]
fn reference_sources_parse() {
    let mut decls = 0;
    for name in ["schema", "policies", "views", "actions", "pages"] {
        let path = app_dir().join(format!("{name}.lingot"));
        let src = std::fs::read_to_string(&path).unwrap();
        let (d, errs) = parse_source(0, &format!("{name}.lingot"), &src);
        assert!(errs.is_empty(), "{name}: {errs:#?}");
        decls += d.len();
    }
    // 2 enums, 5 tables, 5 prédicats, 19 règles, 8 vues, 11 actions, 8 pages, 3 expositions.
    assert_eq!(decls, 2 + 5 + 5 + 19 + 8 + 11 + 8 + 3);
}

#[test]
fn reference_templates_parse() {
    let dir = app_dir().join("templates");
    let mut forms = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let src = std::fs::read_to_string(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        let (t, errs) = parse_template(0, &name, &src);
        assert!(errs.is_empty(), "{name}: {errs:#?}");
        forms += t.forms.len();
    }
    assert_eq!(forms, 1 + 1 + 6 + 1 + 1 + 2 + 1 + 3);
}

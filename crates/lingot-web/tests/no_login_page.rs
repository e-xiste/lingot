//! #39 (26 décembre 2026) : une application sans comptes n'a pas de page de
//! connexion à déclarer. Atlas (public, sans compte) devait en écrire une
//! inutile.

fn check(toml: &str, src: &str) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!(
        "lingot-web-no-login-{}-{}-{}",
        std::process::id(),
        toml.len(),
        src.len()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("templates")).unwrap();
    std::fs::write(dir.join("lingot.toml"), toml).unwrap();
    std::fs::write(dir.join("app.lingot"), src).unwrap();
    std::fs::write(
        dir.join("templates/home.html"),
        "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1></body></html>",
    )
    .unwrap();
    let out = lingot_web::load_program(&dir).map(|_| ()).map_err(|e| e.to_string());
    let _ = std::fs::remove_dir_all(&dir);
    out
}

const BARE: &str = "name = \"open\"\n[server]\nport = 8080\n[data]\npath = \"data/o.redb\"\n";
const NAMED: &str =
    "name = \"open\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/in\"\n[data]\npath = \"data/o.redb\"\n";

const PUBLIC: &str = "
table notes (id id primary key, body text not null);
view all_notes() as select n.id, n.body from notes n order by n.id limit 10 scan (notes);
policy all_notes: public;
page \"/\" () load notes = all_notes() render \"home.html\";
";

#[test]
fn an_application_without_accounts_needs_no_login_page() {
    check(BARE, PUBLIC).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_login_page_is_still_required_with_accounts_or_when_named() {
    // Une page `authenticated` : la page de connexion est exigée.
    let src = format!("{PUBLIC}page \"/me\" () authenticated render \"home.html\";\n");
    let e = check(BARE, &src).unwrap_err();
    assert!(e.contains("E0508") && e.contains("\"/login\""), "{e}");
    // Une vue réservée aux comptes : de même.
    let src = PUBLIC.replace("policy all_notes: public;", "policy all_notes: authenticated;");
    let e = check(BARE, &src).unwrap_err();
    assert!(e.contains("E0508"), "{e}");
    // Nommée dans lingot.toml : exigée, comptes ou non.
    let e = check(NAMED, PUBLIC).unwrap_err();
    assert!(e.contains("E0508") && e.contains("\"/in\""), "{e}");
}

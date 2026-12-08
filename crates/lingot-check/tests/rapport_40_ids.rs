//! Rapport n° 40 (8 décembre 2026, testeur) : la source ne choisit pas les
//! identifiants de ses lignes (aucun autre chemin que le compteur ne pose
//! la clé d'une ligne, donc rien ne la porte au-delà de `MAX_ID`).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r40\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"T\"\nheader = \"X-T\"\n";

fn errors(body: &str) -> Vec<String> {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "table parents (id id primary key, name text not null);\n{body}\npage \"/login\" () render \"login.html\";\n"
            ),
        )],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    });
    assert!(res.program.is_none() || res.errors.is_empty());
    res.errors.iter().map(|e| format!("{} {}", e.code, e.message)).collect()
}

#[test]
fn an_insert_cannot_choose_the_key() {
    let e = errors(
        "action put(i id, name text) as begin insert into parents (id, name) values (:i, :name); end;\npolicy put: operator;",
    );
    assert!(!e.is_empty(), "an insert chose the key of its row");
}

#[test]
fn an_insert_select_cannot_choose_the_key() {
    let e = errors(
        "action put(name text) as begin insert into parents (id, name) select p.id + 1, :name from parents p where p.id = 1; end;\npolicy put: operator;",
    );
    assert!(!e.is_empty(), "an insert ... select chose the key of its row");
}

#[test]
fn an_update_cannot_change_the_key() {
    let e =
        errors("action mv(i id, j id) as begin update parents set id = :j where id = :i; end;\npolicy mv: operator;");
    assert!(!e.is_empty(), "an update changed the key of a row");
}

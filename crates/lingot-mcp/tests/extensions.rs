//! Recettes `extensions` et `extensions-module` (10 décembre 2026) : le bloc
//! de la première, posé dans une application minimale avec le module de
//! l'exemple `examples/extension/`, passe la vérification ; la seconde écrit
//! le module pour la même déclaration.

use lingot_check::ir::CStmt;
use lingot_check::{SourceSet, check};
use lingot_mcp::resources;

fn blocks(text: &str, lang: &str) -> Vec<String> {
    let open = format!("```{lang}\n");
    text.split(&open)
        .skip(1)
        .filter_map(|b| b.split_once("\n```").map(|x| x.0.to_string()))
        .collect()
}

const TABLES: &str = "
table listings (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  base_cents int not null
);
table quotes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  listing_id id not null references listings(id) on delete cascade,
  total_cents int not null
);
policy quote_stay: authenticated;
page \"/login\" () render \"login.html\";
";

#[test]
fn the_extension_recipe_compiles_against_a_real_module() {
    let text = resources::read("lingot://recettes/extensions").unwrap();
    let sql = blocks(&text, "sql");
    assert_eq!(sql.len(), 1);
    let module = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    ))
    .unwrap();
    let res = check(&SourceSet {
        toml: Some(
            "name = \"stays\"\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/s.redb\"\n"
                .into(),
        ),
        files: vec![("app.lingot".into(), format!("{TABLES}\n{}", sql[0]))],
        templates: vec![(
            "login.html".into(),
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>"
                .into(),
        )],
        exts: vec![("tarifs.wasm".into(), module)],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    // La recette dit vrai : l'argument vient d'une lecture, l'appel se fait
    // dans la transaction.
    let a = p.actions.iter().find(|a| a.name == "quote_stay").unwrap();
    assert!(
        a.stmts
            .iter()
            .any(|s| matches!(s, CStmt::LetExtern { early: false, .. }))
    );
    // Les codes d'erreur cités existent.
    for code in ["E0550", "E0551", "E0552", "E0553", "E0554"] {
        assert!(text.contains(code), "{code}");
        assert!(resources::read(&format!("lingot://erreurs/{code}")).is_some(), "{code}");
    }
}

#[test]
fn the_module_recipe_writes_the_function_the_other_recipe_declares() {
    let call = resources::read("lingot://recettes/extensions").unwrap();
    let module = resources::read("lingot://recettes/extensions-module").unwrap();
    let declared = "extern function quote(base_cents int, nights int, guests int, season text) returns int";
    assert!(call.contains(declared));
    assert!(module.contains(declared));
    let rust = blocks(&module, "rust");
    assert_eq!(rust.len(), 1);
    // La signature que E0551 demanderait pour cette déclaration.
    assert!(rust[0].contains(
        "pub unsafe extern \"C\" fn quote(base_cents: i64, nights: i64, guests: i64, season_ptr: u32, season_len: u32) -> i64"
    ));
    assert!(rust[0].contains("pub extern \"C\" fn lingot_alloc(len: u32) -> u32"));
    assert_eq!(blocks(&module, "toml").len(), 1);
    assert!(module.contains("--target wasm32-unknown-unknown"));
}

/// Recette `extensions-vues` (13 décembre 2026) : son bloc passe la
/// vérification avec le module de l'exemple, et ce qu'elle annonce (un appel
/// par ligne rendue, la borne) est ce que la vérification calcule.
#[test]
fn the_per_row_recipe_compiles_and_says_what_check_announces() {
    let text = resources::read("lingot://recettes/extensions-vues").unwrap();
    let sql = blocks(&text, "sql");
    assert_eq!(sql.len(), 1);
    let module = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/extension/app/ext/tarifs.wasm"
    ))
    .unwrap();
    let tables = "
table listings (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null,
  base_cents int not null,
  season text not null
);
page \"/login\" () render \"login.html\";
";
    let res = check(&SourceSet {
        toml: Some(
            "name = \"stays\"\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/s.redb\"\n"
                .into(),
        ),
        files: vec![("app.lingot".into(), format!("{tables}\n{}", sql[0]))],
        templates: vec![(
            "login.html".into(),
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>"
                .into(),
        )],
        exts: vec![("tarifs.wasm".into(), module)],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let v = &p.views[p.view("my_offers").unwrap()];
    assert_eq!(v.calls_max(), 20);
    // Les chiffres de la recette sont ceux du programme.
    assert_eq!(p.config.ext.view_fuel, 20_000_000);
    assert!(text.contains("20 000 000 d'unités, plafond 1 000 000 000"), "{text}");
    assert!(p.externs[0].module.instance_fuel() >= 8_000);
    assert!(text.contains("8 000 unités au moins"), "{text}");
    let notes = lingot_check::report::view_call_lines(&p);
    assert!(notes[0].contains("at most 20 calls per read"), "{notes:?}");
    for code in ["E0553", "E0605"] {
        assert!(text.contains(code), "{code}");
        assert!(resources::read(&format!("lingot://erreurs/{code}")).is_some(), "{code}");
    }
    // Les deux recettes voisines y renvoient.
    let call = resources::read("lingot://recettes/extensions").unwrap();
    assert!(call.contains("lingot://recettes/extensions-vues"));
}

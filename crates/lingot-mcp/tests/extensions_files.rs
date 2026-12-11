//! Recettes `extensions-fichiers` et `extensions-kit` (11 décembre 2026) :
//! le bloc de la première, posé dans une application minimale avec le module
//! de l'exemple, passe la vérification ; la seconde écrit, avec le kit, les
//! fonctions que la première déclare.

use lingot_check::ir::CStmt;
use lingot_check::{SourceSet, check, report};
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
  reference text not null,
  title text not null,
  unique (owner, reference)
);
page \"/login\" () render \"login.html\";
";

#[test]
fn the_files_recipe_compiles_against_a_real_module() {
    let text = resources::read("lingot://recettes/extensions-fichiers").unwrap();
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
    // La recette dit vrai : les deux appels ne dépendent que du fichier
    // reçu, ils se font avant la transaction.
    let a = p.actions.iter().find(|a| a.name == "import_file").unwrap();
    let early: Vec<bool> = a
        .stmts
        .iter()
        .filter_map(|s| match s {
            CStmt::LetExtern { early, .. } => Some(*early),
            _ => None,
        })
        .collect();
    assert_eq!(early, [true, true]);
    // La route d'export passe par le module, sous la règle de sa vue.
    let access = report::access_text(&p);
    assert!(access.contains("called by: get /exports/listings.csv"), "{access}");
    // Les codes d'erreur cités existent.
    for code in ["E0553", "E0605"] {
        assert!(text.contains(code), "{code}");
        assert!(resources::read(&format!("lingot://erreurs/{code}")).is_some(), "{code}");
    }
}

#[test]
fn the_kit_recipe_writes_the_functions_the_other_recipes_declare() {
    let kit = resources::read("lingot://recettes/extensions-kit").unwrap();
    let rust = blocks(&kit, "rust");
    assert_eq!(rust.len(), 1);
    // Aucune colle à écrire : ni `unsafe`, ni `no_mangle`.
    assert!(
        !rust[0].contains("unsafe") && !rust[0].contains("no_mangle"),
        "{}",
        rust[0]
    );
    // La liste `export!` répète les déclarations des deux autres recettes.
    let call = resources::read("lingot://recettes/extensions").unwrap();
    let files = resources::read("lingot://recettes/extensions-fichiers").unwrap();
    for (declared, exported) in [
        (
            "extern function quote(base_cents int, nights int, guests int, season text) returns int",
            "fn quote(base_cents: int, nights: int, guests: int, season: text) -> int;",
        ),
        (
            "extern function read_listings(doc file) returns json",
            "fn read_listings(doc: file) -> json;",
        ),
        (
            "extern function listings_csv(doc json) returns file",
            "fn listings_csv(doc: json) -> file;",
        ),
    ] {
        assert!(call.contains(declared) || files.contains(declared), "{declared}");
        assert!(rust[0].contains(exported), "{exported}");
    }
    // Les commandes du binaire, et la convention nue en renvoi.
    for said in [
        "lingot ext new",
        "lingot ext build",
        "rustup target add wasm32-unknown-unknown",
        "lingot://recettes/extensions-module",
    ] {
        assert!(kit.contains(said), "{said}");
    }
}

/// Le bloc Rust de la recette, tel quel dans le squelette de `lingot ext
/// new` : il compile et ses fonctions sont celles que la recette déclare.
/// Demande `cargo` et la cible `wasm32-unknown-unknown` ; hors suite :
/// `cargo test -p lingot-mcp --test extensions_files -- --ignored`.
#[test]
#[ignore]
fn the_kit_recipe_builds() {
    let kit = resources::read("lingot://recettes/extensions-kit").unwrap();
    let rust = blocks(&kit, "rust");
    let dir = std::env::temp_dir().join(format!("lingot-mcp-kit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lingot.toml"), "name = \"x\"\n").unwrap();
    let bin = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/release/lingot");
    let run = |args: &[&str]| {
        let out = std::process::Command::new(&bin).args(args).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    };
    run(&["ext", "new", dir.to_str().unwrap(), "tarifs"]);
    std::fs::write(dir.join("ext-src/tarifs/src/lib.rs"), &rust[0]).unwrap();
    run(&["ext", "build", dir.to_str().unwrap(), "tarifs"]);
    // Les trois fonctions sont exportées avec les types déclarés.
    let res = check(&SourceSet {
        toml: Some(
            "name = \"stays\"\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/s.redb\"\n"
                .into(),
        ),
        files: vec![(
            "app.lingot".into(),
            "extern function quote(base_cents int, nights int, guests int, season text) returns int from \"tarifs.wasm\";
extern function read_listings(doc file) returns json from \"tarifs.wasm\";
extern function listings_csv(doc json) returns file from \"tarifs.wasm\";
page \"/login\" () render \"login.html\";
"
            .into(),
        )],
        templates: vec![(
            "login.html".into(),
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>"
                .into(),
        )],
        exts: vec![("tarifs.wasm".into(), std::fs::read(dir.join("ext/tarifs.wasm")).unwrap())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let _ = std::fs::remove_dir_all(&dir);
}

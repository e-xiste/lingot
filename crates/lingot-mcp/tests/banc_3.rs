//! Banc n° 3 (12 décembre 2026) : les recettes `roles` et `code`, posées
//! telles quelles dans une application minimale, passent la vérification,
//! et la première prouve son rôle sans dérogation.

use lingot_check::{SourceSet, check};
use lingot_mcp::resources;

/// Les blocs `sql` d'une recette.
fn blocks(text: &str) -> Vec<String> {
    text.split("```sql\n")
        .skip(1)
        .filter_map(|b| b.split_once("\n```").map(|x| x.0.to_string()))
        .collect()
}

const TOML: &str = "name = \"cabinet\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/c.redb\"\n";
const PAGE: &str = "page \"/login\" () render \"login.html\";\n";
const LOGIN: &str = "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Sign in</title></head><body><h1>Sign in</h1></body></html>";

fn program(source: String) -> lingot_check::ir::Program {
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), source)],
        templates: vec![("login.html".into(), LOGIN.into())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

#[test]
fn the_roles_recipe_compiles_and_proves_its_role() {
    let text = resources::read("lingot://recettes/roles").unwrap();
    let sql = blocks(&text);
    // Banc n° 4 (14 décembre 2026) : un troisième bloc, « inviter dans une
    // équipe » (changement délibéré), éprouvé par `tests/banc_4.rs`.
    assert_eq!(sql.len(), 3);
    let p = program(format!("{}\n{}\n{PAGE}", sql[0], sql[1]));
    let access = lingot_check::report::access_text(&p);
    assert!(
        access.contains("global role proven: profiles.role = 'admin'"),
        "{access}"
    );
    // Rapport n° 66 : la recette cloisonne le personnel par `can_manage` ;
    // aucune note sur les porteurs du rôle, ni aucune autre.
    let notes = lingot_check::report::unneeded_unguarded_notes(&p);
    assert!(notes.is_empty(), "{notes:#?}");
    assert!(text.contains("ne cloisonne pas ses porteurs"), "{text}");
    // `invite` ne rend un jeton que pour un dossier sans client, et le
    // jeton expire.
    assert!(
        sql[1].contains("where id = :case_id and client_id is null;")
            && sql[1].contains("check :n = 1 else 'already_joined' status 409;"),
        "{}",
        sql[1]
    );
    assert!(
        sql[1].contains("where invite = :token and invite_until > now();"),
        "{}",
        sql[1]
    );
    // Une seule action du rôle déclare une dérogation, et la recette dit
    // pourquoi. Depuis le 13 décembre 2026 l'invitation n'en déclare
    // plus : le jeton est prouvé, et `lingot access` le nomme.
    let all = format!("{}{}", sql[0], sql[1]);
    assert_eq!(all.matches("unscoped").count(), 1, "{all}");
    assert!(
        access.contains("token proven: cases.invite (") && access.contains("without an account: join_case"),
        "{access}"
    );
    assert!(all.contains("policy rename_case: can_manage(:case_id);"));
    // Les deux formes à vues jointes par `or` que la recette nomme.
    program(format!(
        "{}\n{}\n{PAGE}download \"/cases.csv\" () from all_cases() or my_cases() as csv;\n",
        sql[0], sql[1]
    ));
    // Sans l'exigence du rôle sur `set_role`, plus rien n'est prouvé.
    let open = sql[0].replace(
        "policy set_role: is_admin() unscoped (profiles);",
        "policy set_role: authenticated unscoped (profiles);",
    );
    let res = check(&SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{open}\n{PAGE}"))],
        templates: vec![("login.html".into(), LOGIN.into())],
        ..Default::default()
    });
    assert!(res.errors.iter().any(|e| e.code == "E0305"), "{:#?}", res.errors);
}

#[test]
fn the_code_recipe_compiles() {
    let text = resources::read("lingot://recettes/code").unwrap();
    let sql = blocks(&text);
    assert_eq!(sql.len(), 1);
    program(format!(
        "table orders (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade
);
predicate owns_order(order_id id) as
  exists (select 1 from orders o where o.id = :order_id and o.owner = session.user_id);
{}\n{PAGE}",
        sql[0]
    ));
    // Rapport n° 66 : un code par compte, pas de nouveau code dans la
    // fenêtre, et la référence dit qu'un rôle global ne cloisonne pas.
    assert!(
        sql[0].contains("unique (owner)") && sql[0].contains("status 409"),
        "{}",
        sql[0]
    );
    assert!(!sql[0].contains("unique (owner, order_id)"), "{}", sql[0]);
    let acces = resources::read("lingot://ref/acces").unwrap();
    assert!(acces.contains("ne cloisonne pas ses porteurs"), "{acces}");
    // La fiche du champ renvoie à la recette.
    let sheet = resources::read("lingot://ui/composants/inputotp").unwrap();
    assert!(
        sheet.contains("random_code(6)") && sheet.contains("lingot://recettes/code"),
        "{sheet}"
    );
}

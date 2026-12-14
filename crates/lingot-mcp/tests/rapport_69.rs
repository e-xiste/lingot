//! Rapport n° 69 (14 décembre 2026) : la recette `partage` porte la demande
//! d'accès approuvée par son `id`, et elle compile telle quelle, sans
//! dérogation.

use lingot_check::{SourceSet, check};
use lingot_mcp::resources;

/// Ce que la recette suppose déjà écrit : le conteneur, son contenu, et les
/// vues et actions que ses règles nomment.
const CONTEXT: &str = "
table notebooks (id id primary key, name text not null);
table notes (id id primary key, notebook_id id not null references notebooks(id) on delete cascade, body text not null);
view notebook_notes(notebook_id id) as
  select n.id, n.body from notes n where n.notebook_id = :notebook_id order by n.id limit 50;
action create_note(notebook_id id, body text) as
begin insert into notes (notebook_id, body) values (:notebook_id, :body); end;
action delete_note(note_id id) as begin delete from notes where id = :note_id; end;
action ask(notebook_id id) as
begin insert into requests (notebook_id) values (:notebook_id) on conflict do nothing; end;
policy ask: authenticated;
policy create_notebook: authenticated;
";

fn errors(source: String) -> Vec<lingot_syntax::Diagnostic> {
    check(&SourceSet {
        toml: Some("name = \"carnets\"\n[data]\npath = \"data/c.redb\"\n".into()),
        files: vec![("app.lingot".into(), source)],
        ..Default::default()
    })
    .errors
}

#[test]
fn the_sharing_recipe_approves_a_request_by_its_id_without_unscoped() {
    let text = resources::read("lingot://recettes/partage").unwrap();
    let sql: Vec<&str> = text
        .split("```sql\n")
        .skip(1)
        .filter_map(|b| b.split_once("\n```").map(|x| x.0))
        .collect();
    assert_eq!(sql.len(), 3, "{text}");
    assert!(sql[2].contains("action approve(request_id id)") && !sql[2].contains("unscoped"));
    let source = format!("{CONTEXT}\n{}", sql.join("\n"));
    let errs = errors(source.clone());
    assert!(errs.is_empty(), "{errs:#?}");
    // La règle qui ne prouve que le demandeur, que la recette dit refusée.
    let weak = source.replace(
        "join members m on m.notebook_id = r.notebook_id\n  where r.id = :request_id and m.user_id = session.user_id and m.role = 'owner'",
        "where r.id = :request_id and r.user_id = session.user_id",
    );
    assert_ne!(weak, source);
    let errs = errors(weak);
    assert!(errs.iter().any(|e| e.code == "E0305"), "{errs:#?}");
    assert!(text.contains("reste refusée (E0305)"));
}

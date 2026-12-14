//! Banc n° 4 (14 décembre 2026) : les recettes touchées, posées telles
//! quelles dans une application minimale, passent la vérification.

use lingot_check::{SourceSet, check};
use lingot_mcp::resources;

/// Les blocs `sql` d'une recette.
fn blocks(text: &str) -> Vec<String> {
    text.split("```sql\n")
        .skip(1)
        .filter_map(|b| b.split_once("\n```").map(|x| x.0.to_string()))
        .collect()
}

const TOML: &str = "name = \"equipe\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/e.redb\"\n";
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

/// « Inviter dans une équipe » : la place est la ligne de membre sans
/// compte ; aucune dérogation, et l'administrateur nomme un responsable sans
/// `unscoped` parce que `manages` l'admet à côté de l'épreuve du rôle.
#[test]
fn the_team_invitation_of_the_roles_recipe_compiles_without_unscoped() {
    let text = resources::read("lingot://recettes/roles").unwrap();
    let sql = blocks(&text);
    assert!(!sql[2].contains("unscoped"), "{}", sql[2]);
    let manager = "
action invite_manager(team_id id) as
begin
  let token = random_token();
  insert into members (team_id, role, invite, invite_until)
    values (:team_id, 'manager', :token, now() + interval '7 days');
  return :token as token;
end;
policy invite_manager: is_admin();
view team_members(team_id id) as
  select m.id, m.role, m.user_id is null as pending from members m
  where m.team_id = :team_id order by m.id limit 100;
policy team_members: manages(:team_id);
";
    assert!(text.contains("policy invite_manager: is_admin();"), "{text}");
    let p = program(format!("{}\n{}\n{manager}\n{PAGE}", sql[0], sql[2]));
    let access = lingot_check::report::access_text(&p);
    assert!(
        !access.contains("invite_manager: is_admin() unscoped")
            && !access.contains("accept_invite: authenticated unscoped"),
        "{access}"
    );
}

/// La recette `debit` : la règle à débit compile, `lingot access` la liste,
/// et la note d'une action `public` sans limite ne sort plus.
#[test]
fn the_rate_recipe_compiles_and_lists_its_limit() {
    let text = resources::read("lingot://recettes/debit").unwrap();
    let sql = blocks(&text);
    assert_eq!(sql.len(), 1);
    let tables = "
table parcels (id id primary key, code text not null, unique (code));
table visits (id id primary key, parcel_id id not null references parcels(id) on delete cascade, token text not null, unique (token));
";
    let p = program(format!("{tables}\n{}\n{PAGE}", sql[0]));
    let access = lingot_check::report::access_text(&p);
    assert!(
        access.contains("limit 10 failures per interval '10 minutes'"),
        "{access}"
    );
    assert!(lingot_check::report::unlimited_public_notes(&p).is_empty());
    for word in ["Retry-After", "request.retry_after", "by account", "rate_limited"] {
        assert!(text.contains(word), "{word}");
    }
}

/// Ce que le banc a cherché sans le trouver est dit là où il l'a cherché.
#[test]
fn the_references_say_what_the_bench_looked_for() {
    let read = |u: &str| resources::read(u).unwrap();
    let views = read("lingot://ref/vues");
    assert!(
        views.contains("group by g.value") && views.contains("unaccent("),
        "{views}"
    );
    assert!(read("lingot://recettes/images").contains("image/jpeg"));
    let run = read("lingot://recettes/exploitation");
    assert!(
        run.contains("; <précision>") && run.contains("`_csrf` n'est écrit que dans un formulaire"),
        "{run}"
    );
    assert!(read("lingot://recettes/recherche").contains("found_cursor"));
    assert!(read("lingot://spec").contains("`recettes/debit`"));
}

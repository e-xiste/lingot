//! `lingot access` signale la vue `authenticated` qu'un paramètre
//! identifiant ouvre à tout compte connecté (décision du 8 décembre 2026,
//! « Lecture par un identifiant deviné ») : champ `guessable`, ligne sous
//! `review first`, correction proposée. Et ne signale pas les formes saines.

use lingot_check::ir::Program;
use lingot_check::report::{Guessable, access, access_json, access_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"g\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/g.redb\"\n[operator]\ntoken_env = \"OPS\"\nheader = \"X-Ops\"\n";

const BASE: &str = "
table notebooks (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  slug text not null,
  unique (slug)
);
table notes (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  notebook_id id not null references notebooks(id) on delete cascade,
  title text not null,
  body text not null
);
table pages (id id primary key, notebook_id id not null references notebooks(id) on delete cascade, body text not null);
table groups (id id primary key, name text not null);
table group_members (
  id id primary key,
  group_id id not null references groups(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (group_id, user_id)
);
table posts (id id primary key, group_id id not null references groups(id) on delete cascade, body text not null);
table tags (id id primary key, name text not null);
table orders (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  tag_id id not null references tags(id) on delete cascade
);
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, bio text not null, unique (user_id));
predicate can_read(notebook_id id) as
  exists (select 1 from notebooks b where b.id = :notebook_id and b.owner = session.user_id);
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn try_prog(extra: &str) -> Result<Program, String> {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!("{BASE}\npage \"/login\" () render \"login.html\";\n{extra}"),
        )],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    if res.errors.is_empty() {
        Ok(res.program.unwrap())
    } else {
        Err(format!("{extra}\n{:#?}", res.errors))
    }
}

fn prog(extra: &str) -> Program {
    try_prog(extra).unwrap_or_else(|e| panic!("{e}"))
}

fn guessable(extra: &str) -> Vec<Guessable> {
    let p = prog(extra);
    access(&p)
        .into_iter()
        .find(|e| e.name == "v")
        .unwrap()
        .scope
        .unwrap()
        .guessable
}

/// La règle que propose la correction : entre « `policy v: » et « ;` ».
fn proposed_rule(fix: &str) -> &str {
    let start = fix.find("`policy v: ").expect(fix) + "`policy v: ".len();
    let end = start + fix[start..].find(";`").expect(fix);
    &fix[start..end]
}

/// Appliquer la règle proposée compile, et la vue n'est plus signalée.
fn fix_applies(view: &str, g: &Guessable) {
    let rule = proposed_rule(&g.fix);
    let fixed = format!("{view}\npolicy v: {rule};");
    let p = try_prog(&fixed).unwrap_or_else(|e| panic!("proposed rule does not compile: {e}"));
    let entry = access(&p).into_iter().find(|e| e.name == "v").unwrap();
    assert!(entry.scope.unwrap().guessable.is_empty(), "{fixed}");
    // `public`, l'autre issue, compile aussi et n'est pas signalée.
    let public = try_prog(&format!("{view}\npolicy v: public;")).unwrap();
    assert!(
        access(&public)
            .into_iter()
            .find(|e| e.name == "v")
            .unwrap()
            .scope
            .unwrap()
            .guessable
            .is_empty()
    );
}

const BY_NOTEBOOK: &str = "view v(notebook_id id) as select n.id, n.title from notes n
  where n.notebook_id = :notebook_id order by n.id page 20;";

#[test]
fn a_container_chosen_by_a_parameter_under_authenticated_is_flagged() {
    let extra = format!("{BY_NOTEBOOK}\npolicy v: authenticated;");
    let g = guessable(&extra);
    assert_eq!(g.len(), 1, "{g:#?}");
    assert_eq!(g[0].param, "notebook_id");
    assert_eq!(g[0].column, "notes.notebook_id");
    assert_eq!(g[0].designates, "notebooks");
    assert!(
        g[0].fix.contains(
            "`policy v: exists (select 1 from notebooks x where x.id = :notebook_id and x.owner = session.user_id);`"
        ),
        "{}",
        g[0].fix
    );
    assert!(g[0].fix.contains("`policy v: public;`"), "{}", g[0].fix);
    fix_applies(BY_NOTEBOOK, &g[0]);

    let p = prog(&extra);
    let text = access_text(&p);
    assert!(
        text.contains("  views any signed-in user reads by a guessed id (see `guessable`): v\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "  guessable: notes.notebook_id = :notebook_id: any signed-in user reads the rows of any `notebooks` whose id they guess\n    fix: if a row of `notebooks` is not for every signed-in user, control `:notebook_id` in the policy: `policy v: exists ("
        ),
        "{text}"
    );
}

#[test]
fn the_json_field_is_stable() {
    let p = prog(&format!("{BY_NOTEBOOK}\npolicy v: authenticated;"));
    let json = access_json(&p);
    let expected = format!(
        ",\"guessable\":[{{\"param\":\"notebook_id\",\"column\":\"notes.notebook_id\",\"designates\":\"notebooks\",\"fix\":{}}}],\"scope\":{{\"kind\":\"none\"",
        lingot_syntax::diag::json_str(&guessable(&format!("{BY_NOTEBOOK}\npolicy v: authenticated;"))[0].fix)
    );
    assert!(json.contains(&expected), "{json}");
    // Absent quand rien n'est signalé.
    let p = prog(&format!("{BY_NOTEBOOK}\npolicy v: can_read(:notebook_id);"));
    assert!(!access_json(&p).contains("\"guessable\""));
    assert!(!access_text(&p).contains("guessable"));
}

#[test]
fn a_row_chosen_by_its_id_is_flagged() {
    let view = "view v(id id) returns one as select n.id, n.title from notes n where n.id = :id;";
    let g = guessable(&format!("{view}\npolicy v: authenticated;"));
    assert_eq!(g.len(), 1);
    assert_eq!((g[0].column.as_str(), g[0].designates.as_str()), ("notes.id", "notes"));
    fix_applies(view, &g[0]);
}

#[test]
fn a_search_bounded_by_a_parameter_is_flagged() {
    let view = "view v(notebook_id id, q text = null) as select n.id, n.title from notes n
  where n.notebook_id = :notebook_id and matches(n.title, n.body, :q)
  order by rank desc, n.id desc page 20;";
    let g = guessable(&format!("{view}\npolicy v: authenticated;"));
    assert_eq!(g.len(), 1, "{g:#?}");
    assert_eq!(g[0].column, "notes.notebook_id");
    fix_applies(view, &g[0]);
}

#[test]
fn a_container_without_an_owner_is_controlled_through_its_members() {
    let view = "view v(group_id id) as select x.id, x.body from posts x
  where x.group_id = :group_id order by x.id page 20;";
    let g = guessable(&format!("{view}\npolicy v: authenticated;"));
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].designates, "groups");
    assert_eq!(
        proposed_rule(&g[0].fix),
        "exists (select 1 from group_members m where m.group_id = :group_id and m.user_id = session.user_id)"
    );
    fix_applies(view, &g[0]);
}

#[test]
fn an_account_chosen_by_a_parameter_is_flagged() {
    let view = "view v(user_id id) returns one as select p.id, p.bio from profiles p where p.user_id = :user_id;";
    let g = guessable(&format!("{view}\npolicy v: authenticated;"));
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].designates, "auth_user");
    assert_eq!(proposed_rule(&g[0].fix), ":user_id = session.user_id");
    fix_applies(view, &g[0]);
}

#[test]
fn a_parameter_on_a_joined_parent_is_flagged() {
    let view = "view v(notebook_id id) as select n.id, b.slug from notes n join notebooks b on b.id = n.notebook_id
  where b.id = :notebook_id order by n.id page 20;";
    let g = guessable(&format!("{view}\npolicy v: authenticated;"));
    assert!(
        g.iter()
            .any(|x| x.column == "notebooks.id" && x.designates == "notebooks"),
        "{g:#?}"
    );
    fix_applies(view, &g[0]);
}

// Faux positifs évités.

#[test]
fn a_rule_that_controls_the_parameter_is_not_flagged() {
    assert!(guessable(&format!("{BY_NOTEBOOK}\npolicy v: can_read(:notebook_id);")).is_empty());
}

#[test]
fn public_and_operator_views_are_not_flagged() {
    assert!(guessable(&format!("{BY_NOTEBOOK}\npolicy v: public;")).is_empty());
    assert!(guessable(&format!("{BY_NOTEBOOK}\npolicy v: operator;")).is_empty());
}

#[test]
fn a_row_bounded_by_the_user_is_not_flagged() {
    // Même ligne : son compte est l'appelant.
    assert!(
        guessable(
            "view v(id id) returns one as select n.id, n.title from notes n where n.id = :id and n.owner = session.user_id;
             policy v: authenticated;"
        )
        .is_empty()
    );
    assert!(
        guessable(
            "view v(notebook_id id) as select n.id from notes n
               where n.notebook_id = :notebook_id and n.owner = session.user_id order by n.id page 20;
             policy v: authenticated;"
        )
        .is_empty()
    );
    // Enfant direct d'une ligne bornée, sans compte propre.
    assert!(
        guessable(
            "view v(id id) returns one as select g.id, g.body from notebooks b join pages g on g.notebook_id = b.id
               where b.owner = session.user_id and g.id = :id;
             policy v: authenticated;"
        )
        .is_empty()
    );
}

#[test]
fn a_parameter_that_is_not_an_identifier_is_not_flagged() {
    // Une clé `unique` de texte (un nom public, un `handle`) n'est pas une
    // colonne `id` ou `references`.
    assert!(
        guessable(
            "view v(slug text) returns one as select b.id from notebooks b where b.slug = :slug;
             policy v: authenticated;"
        )
        .is_empty()
    );
}

#[test]
fn a_rule_that_does_not_read_the_parameter_stays_under_unruled() {
    // Une règle autre qu'`authenticated` qui ne lit pas le paramètre : la
    // ligne `unruled` déjà existante, pas `guessable`.
    let p = prog(&format!(
        "{BY_NOTEBOOK}\npolicy v: exists (select 1 from profiles p where p.user_id = session.user_id);"
    ));
    let s = access(&p).into_iter().find(|e| e.name == "v").unwrap().scope.unwrap();
    assert!(s.guessable.is_empty());
    assert_eq!(s.unruled, ["notebook_id"]);
}

#[test]
fn a_catalogue_is_flagged_with_its_own_advice() {
    // `tags` n'a ni colonne de compte ni table de membres : `orders` la
    // désigne et porte un compte, mais sans `unique (tag_id, user_id)` ce
    // n'est pas une table de membres.
    let g = guessable(
        "view v(id id) returns one as select t.id, t.name from tags t where t.id = :id;
         policy v: authenticated;",
    );
    assert_eq!(g.len(), 1);
    assert_eq!(g[0].designates, "tags");
    assert!(
        g[0].fix
            .starts_with("`tags` has no account column and no members table")
            && g[0]
                .fix
                .contains("if it is a catalogue every signed-in user may read, this is intended")
            && g[0].fix.ends_with("`policy v: public;`"),
        "{}",
        g[0].fix
    );
}

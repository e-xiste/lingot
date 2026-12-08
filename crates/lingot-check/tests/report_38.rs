//! Rapport n° 38 du testeur (8 décembre 2026) : la portée `conditional` de
//! `lingot access` voit `session.user_id` où qu'il soit dans la vue, sous un
//! `case`, dans un `left join ... on`, dans la projection ou dans un `check`
//! (même parcours exhaustif que le cache partagé des images).

use lingot_check::report::access;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r38\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n";

const BASE: &str = "
table photos (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  title text not null
);
table overrides (
  id id primary key,
  photo_id id not null references photos(id) on delete cascade,
  owner id not null references auth_user(id) on delete cascade,
  title text not null,
  unique (photo_id, owner)
);
page \"/login\" () render \"login.html\";
";

fn kind(view: &str) -> &'static str {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{view}\npolicy v: public;"))],
        templates: vec![(
            "login.html".into(),
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>"
                .into(),
        )],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{view}\n{:#?}", res.errors);
    let p = res.program.unwrap();
    access(&p)
        .into_iter()
        .find(|e| e.name == "v")
        .unwrap()
        .scope
        .unwrap()
        .kind
}

#[test]
fn a_view_without_the_caller_is_none() {
    assert_eq!(
        kind("view v(id id) returns one as select p.title from photos p where p.id = :id;"),
        "none"
    );
}

#[test]
fn the_caller_under_a_case_in_a_left_join_is_conditional() {
    assert_eq!(
        kind(
            "view v(id id) returns one as select o.title from photos p left join overrides o on o.photo_id = p.id and o.owner = case when true then session.user_id end where p.id = :id;"
        ),
        "conditional"
    );
}

#[test]
fn the_caller_in_a_check_is_conditional() {
    assert_eq!(
        kind(
            "view v(id id) returns one as check case when session.user_id is null then false else true end else 'nope' select p.title from photos p where p.id = :id;"
        ),
        "conditional"
    );
}

/// La projection ne choisit aucune ligne : `conditional` ne la lit pas
/// (`lingot access` des applications d'exemple inchangé). Une image, elle, ne
/// projette que sa colonne `file` : le calcul du cache partagé lit quand
/// même toute la requête (`any_query_all`).
#[test]
fn the_caller_in_the_projection_alone_is_not_a_condition() {
    assert_eq!(
        kind(
            "view v(id id) returns one as select case when p.owner = session.user_id then p.title else 'hidden' end as t from photos p where p.id = :id;"
        ),
        "none"
    );
}

//! Rapport 38 : `Download::shared` (cache partagé d'une image) dit `true`
//! pour des vues dont la réponse dépend de l'appelant.
//!
//! Cause : `compile::any_expr`, dont se sert le calcul de `shared`
//! (`pages.rs`, `any_query(&view.query, ..)` et `view.checks`), ne descend
//! pas dans `case`, ni dans les autres nœuds qu'il ne nomme pas (`Arith`,
//! `Concat`, `Unary`, `Contains`, `StartsWith`, `Only`, `Json`, `Round`) :
//! un `session.user_id` placé sous un `case` n'est pas vu. `user_conds`
//! (marcheur complet sur la source) ne couvre que le `where` et les
//! `join ... on` intérieurs : un `left join ... on` ou un `check` y échappe.
//!
//! Correction proposée : rendre `any_expr` exhaustif (descendre dans chaque
//! variante qui porte des sous-expressions, comme `slots_of`), ou calculer
//! `shared` sur la source par `mentions_user` étendu à toute la vue
//! (`left join`, `check`).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"pics\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/p.redb\"\n";

const SOURCE: &str = "
table photos (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  pic file not null
);
table overrides (
  id id primary key,
  photo_id id not null references photos(id) on delete cascade,
  owner id not null references auth_user(id) on delete cascade,
  pic file not null,
  unique (photo_id, owner)
);
page \"/login\" () render \"login.html\";
";

#[track_caller]
fn shared(view: &str) -> bool {
    let s = SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{SOURCE}\n{view}\npolicy cover: public;\ndownload \"/covers/{{id}}\" (id id) from cover(id => :id) as image;"
            ),
        )],
        templates: vec![(
            "login.html".into(),
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>"
                .into(),
        )],
        ..Default::default()
    };
    let r = check(&s);
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.unwrap().downloads[0].shared
}

/// Témoin : la même vue, `session.user_id` écrit sans `case`, n'est pas
/// partagée (le calcul voit le `left join ... on`).
#[test]
fn witness_a_plain_left_join_on_the_caller_is_private() {
    assert!(!shared(
        "view cover(id id) returns one as select o.pic from photos p left join overrides o on o.photo_id = p.id and o.owner = session.user_id where p.id = :id;"
    ));
}

/// Cas minimal : l'image rendue est celle que l'appelant a posée
/// (`overrides.owner = session.user_id`), mais l'égalité passe par un
/// `case`. La route reçoit `Cache-Control: public, no-cache` : un cache
/// partagé peut garder l'image d'un compte sous un chemin que tous
/// demandent, ce que la décision « public seulement pour une image que tout
/// appelant voit pareille » exclut (cas `/me/cover`).
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_caller_read_under_a_case_in_a_left_join_is_not_shared() {
    assert!(
        !shared(
            "view cover(id id) returns one as select o.pic from photos p left join overrides o on o.photo_id = p.id and o.owner = case when true then session.user_id end where p.id = :id;"
        ),
        "the image depends on the caller: it must not be `public`"
    );
}

/// Même défaut par un `check` : l'anonyme reçoit 400, un compte reçoit
/// l'image, et la route est dite `public`.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_check_on_the_caller_under_a_case_is_not_shared() {
    assert!(
        !shared(
            "view cover(id id) returns one as check case when session.user_id is null then false else true end else 'nope' select p.pic from photos p where p.id = :id;"
        ),
        "the answer depends on the caller: it must not be `public`"
    );
}

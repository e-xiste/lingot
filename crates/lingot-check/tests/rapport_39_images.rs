//! Rapport n° 39 (8 décembre 2026, testeur) : contre-essai de
//! `Download::shared` après `compile::any_child` / `any_query_all`
//! (rapport n° 38). Pistes sans défaut : chaque forme ci-dessous lit
//! l'appelant ailleurs que dans le `where` et n'est pas partagée. Un tri,
//! une projection calculée ou un `case` sur la colonne `file` ne
//! s'écrivent pas dans une vue de fichier (« a `file` cannot be read,
//! compared, computed or returned here ») : pas de cas à éprouver.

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
predicate mine(u id) as :u = session.user_id;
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

/// Témoin : sans lecture de l'appelant, l'image est partagée.
#[test]
fn witness_a_caller_free_view_is_shared() {
    assert!(shared(
        "view cover(id id) returns one as select p.pic from photos p where p.id = :id;"
    ));
}

/// L'appelant lu par un prédicat dans un `left join ... on`.
#[test]
fn a_caller_read_through_a_predicate_in_a_left_join_is_not_shared() {
    assert!(!shared(
        "view cover(id id) returns one as select o.pic from photos p left join overrides o on o.photo_id = p.id and mine(o.owner) where p.id = :id;"
    ));
}

//! Rapport n° 38 (8 décembre 2026, testeur) : vues `authenticated` lues par
//! un identifiant deviné que `lingot access` ne signale pas (`guessable`
//! vide). Gravité : faux négatif d'un outil de relecture de sécurité (la
//! vue compile et sert ; seul le signalement manque). Chaque test est ignoré
//! pour garder la suite verte.
//!
//! Cause commune : `report::view_scope` ne relève un paramètre identifiant
//! que dans une égalité de premier niveau `colonne = :p` (`top_eqs`) ou
//! l'accès d'un `left join`. Toute autre forme qui choisit les lignes par
//! `:p` passe inaperçue, alors que la vue rend les mêmes lignes d'autrui.
//!
//! Correction proposée : relever tout paramètre que la vue compare à une
//! colonne `id` ou `references` n'importe où dans le `where` / `on` d'une
//! requête de données, `exists` compris (la vue rend les lignes qu'il
//! filtre), sous `or`, dans une expression (`coalesce(:p, 0)`), ou en borne
//! d'intervalle ; au plus strict, toute lecture d'un paramètre de type `id`
//! par la requête d'une vue `authenticated` dont la règle ne le lit pas.

use lingot_check::report::access;
use lingot_check::{SourceSet, check};

const TOML: &str =
    "name = \"g\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/g.redb\"\n";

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
  title text not null
);
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

/// La vue `v` compile et `lingot access` la signale `guessable`.
#[track_caller]
fn flagged(view: &str) {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{view}\npolicy v: authenticated;"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{view}\n{:#?}", res.errors);
    let p = res.program.unwrap();
    let scope = access(&p).into_iter().find(|e| e.name == "v").unwrap().scope.unwrap();
    assert!(
        !scope.guessable.is_empty(),
        "not flagged as guessable: {view}\nchosen={:?} unruled={:?}",
        scope.chosen,
        scope.unruled
    );
}

/// `or` : deux carnets devinés au lieu d'un.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_guessed_id_under_or_is_flagged() {
    flagged(
        "view v(a id, b id) as select n.id, n.title from notes n
  where n.notebook_id = :a or n.notebook_id = :b order by n.id limit 20 scan (notes);",
    );
}

/// Semi-jointure : `exists` choisit les notes du carnet deviné. La vue rend
/// ces notes ; « un `exists` ne rend rien » ne vaut que pour sa propre
/// table.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_guessed_id_in_an_exists_that_picks_the_rows_is_flagged() {
    flagged(
        "view v(a id) as select n.id, n.title from notes n
  where exists (select 1 from notebooks b where b.id = :a and b.id = n.notebook_id) order by n.id limit 20 scan (notes);",
    );
}

/// Expression autour du paramètre : le plan y voit une égalité d'index
/// (`scan (notes)` y est refusé comme inutile, E0406), le rapport non.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_guessed_id_inside_an_expression_is_flagged() {
    flagged(
        "view v(a id) as select n.id, n.title from notes n
  where n.notebook_id = coalesce(:a, 0) order by n.id limit 20;",
    );
}

/// Intervalle réduit à un point : la même lecture qu'une égalité.
#[test]
#[ignore = "rapport 38 : défaut à corriger"]
fn a_guessed_id_as_both_bounds_of_a_range_is_flagged() {
    flagged(
        "view v(a id) as select n.id, n.title from notes n
  where n.notebook_id >= :a and n.notebook_id <= :a order by n.id limit 20 scan (notes);",
    );
}

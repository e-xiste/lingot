//! Rapport n° 39 (8 décembre 2026, testeur) : contre-essai de
//! `report::param_reads` (signalement `guessable` de `lingot access`,
//! rapport n° 38). Gravité des défauts : faux négatif d'un outil de
//! relecture de sécurité (la vue compile et sert ; seul le signalement
//! manque).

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

/// La vue compile ; rend sa liste `guessable`.
#[track_caller]
fn guessable(view: &str) -> Vec<String> {
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{view}\npolicy v: authenticated;"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    assert!(res.errors.is_empty(), "{view}\n{:#?}", res.errors);
    let p = res.program.unwrap();
    let scope = access(&p).into_iter().find(|e| e.name == "v").unwrap().scope.unwrap();
    scope.guessable.iter().map(|g| format!("{g:?}")).collect()
}

#[track_caller]
fn flagged(view: &str) {
    let g = guessable(view);
    assert!(!g.is_empty(), "not flagged as guessable: {view}");
}

#[track_caller]
fn not_flagged(view: &str) {
    let g = guessable(view);
    assert!(g.is_empty(), "flagged as guessable: {view}\n{g:?}");
}

/// Piste sans défaut : `between` sur un identifiant.
#[test]
fn a_guessed_id_in_a_between_is_flagged() {
    flagged(
        "view v(a id, b id) as select n.id, n.title from notes n
  where n.notebook_id between :a and :b order by n.id limit 20 scan (notes);",
    );
}

/// Piste sans défaut : la comparaison sous un `case`.
#[test]
fn a_guessed_id_under_a_case_is_flagged() {
    flagged(
        "view v(a id, all bool) as select n.id, n.title from notes n
  where case when :all then true else n.notebook_id = :a end order by n.id limit 20 scan (notes);",
    );
}

/// Piste sans défaut (faux positif) : la sous-requête lie la ligne lue par
/// le paramètre à l'appelant.
#[test]
fn a_guessed_id_bound_to_the_caller_in_an_exists_is_not_flagged() {
    not_flagged(
        "view v(a id) as select n.id, n.title from notes n
  where exists (select 1 from notebooks b where b.id = :a and b.owner = session.user_id and b.id = n.notebook_id)
  order by n.id limit 20 scan (notes);",
    );
}

/// Gravité : faux négatif de l'outil de relecture.
///
/// `param_reads` saute **toute** une sous-requête dès qu'elle porte une
/// égalité de premier niveau avec `session.user_id` (`skip`), même quand
/// cette égalité lie une autre ligne que celle que le paramètre choisit.
/// Ici l'`exists` ne demande que « l'appelant possède un carnet
/// quelconque » ; `n.notebook_id = :a`, posé dans le même `exists`, choisit
/// les notes de la vue extérieure par un carnet deviné. La vue rend les
/// notes de n'importe quel carnet à tout compte qui en possède un.
///
/// Correction proposée : ne sauter une comparaison que si la ligne qu'elle
/// lit (son emplacement) est elle-même liée à l'appelant (égalité de
/// session sur cet emplacement, ou jointure de confiance vers lui) ; une
/// comparaison qui porte sur un emplacement de la requête extérieure n'est
/// jamais couverte par la session de la sous-requête.
#[test]
#[ignore = "rapport 39 : défaut à corriger"]
fn a_guessed_id_beside_an_unrelated_session_equality_in_an_exists_is_flagged() {
    flagged(
        "view v(a id) as select n.id, n.title from notes n
  where exists (select 1 from notebooks b where b.owner = session.user_id and n.notebook_id = :a)
  order by n.id limit 20 scan (notes);",
    );
}

/// Même cause, l'emplacement du paramètre étant dans la sous-requête : une
/// deuxième table de l'`exists`, non liée à l'appelant, choisie par `:a`.
#[test]
#[ignore = "rapport 39 : défaut à corriger"]
fn a_guessed_id_on_an_unbound_table_of_an_exists_is_flagged() {
    flagged(
        "view v(a id) as select n.id, n.title from notes n
  where exists (select 1 from notebooks b join notes c on c.notebook_id = :a
                where b.owner = session.user_id and c.id = n.id)
  order by n.id limit 20 scan (notes);",
    );
}

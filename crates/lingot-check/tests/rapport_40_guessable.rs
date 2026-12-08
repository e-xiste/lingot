//! Rapport n° 40 (8 décembre 2026, testeur) : contre-essai de
//! `report::param_reads` après le rapport n° 39 (emplacement lié par
//! `same_row`, par une requête englobante). Gravité des défauts : faux
//! négatif ou faux positif d'un outil de relecture (`lingot access`) ; la
//! vue compile et sert dans tous les cas.

use lingot_check::report::access;
use lingot_check::{SourceSet, check};

const TOML: &str =
    "name = \"g40\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/g.redb\"\n";

const BASE: &str = "
table products (id id primary key, name text not null);
table orders (
  id id primary key,
  buyer id not null default session.user_id references auth_user(id) on delete cascade,
  product_id id not null references products(id) on delete cascade,
  address text not null
);
table notebooks (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  slug text not null,
  unique (slug)
);
table pages (
  id id primary key,
  notebook_id id not null references notebooks(id) on delete cascade,
  body text not null
);
page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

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

/// Témoin : au premier niveau, la commande d'un autre acheteur du même
/// produit (sœur de la commande de l'appelant par `product_id`) n'est pas
/// liée à l'appelant : signalée.
#[test]
fn witness_a_sibling_order_at_top_level_is_flagged() {
    flagged(
        "view v(oid id) as select x.address from orders o join orders x on x.product_id = o.product_id
  where o.buyer = session.user_id and x.id = :oid order by x.id limit 20;",
    );
}

/// Défaut (faux négatif) : la même sœur, dans un `exists`. `param_reads`
/// lie `x` par `same_row(x.product_id, o.product_id)` : deux colonnes qui
/// désignent le même **produit**, pas la même commande. La vue dit si la
/// commande `:oid` d'un autre acheteur porte un produit que l'appelant a
/// acheté. Au premier niveau (`view_scope`), on ne remonte pas au parent
/// pour redescendre vers ses autres enfants ; dans une sous-requête, si.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn a_sibling_order_in_an_exists_is_flagged() {
    flagged(
        "view v(oid id) as select p.name from products p
  where exists (select 1 from orders o join orders x on x.product_id = o.product_id
                where o.buyer = session.user_id and x.id = :oid)
  order by p.id limit 20 scan (products);",
    );
}

/// Témoin : au premier niveau, une page du carnet de l'appelant (enfant
/// sans compte d'une ligne liée) n'est pas signalée.
#[test]
fn witness_a_page_of_the_callers_notebook_at_top_level_is_not_flagged() {
    not_flagged(
        "view v(pid id) as select nb.slug from notebooks nb join pages g on g.notebook_id = nb.id
  where nb.owner = session.user_id and g.id = :pid order by nb.id limit 20;",
    );
}

/// Défaut (faux positif) : la même page, lue dans un `exists` corrélé au
/// carnet de l'appelant (lié au premier niveau de la vue). `param_reads`
/// est appelé avec `bound = []` pour la requête de premier niveau : le
/// lien de `nb` à l'appelant n'est pas transmis à la sous-requête.
#[test]
#[ignore = "rapport 40 : défaut à corriger"]
fn a_page_of_the_callers_notebook_in_an_exists_is_not_flagged() {
    not_flagged(
        "view v(pid id) as select nb.slug from notebooks nb
  where nb.owner = session.user_id and exists (select 1 from pages g where g.notebook_id = nb.id and g.id = :pid) order by nb.id limit 20;",
    );
}

/// Piste sans défaut : un `exists` qui lie sa propre ligne et lit un
/// enfant sans compte de cette ligne.
#[test]
fn a_page_of_a_notebook_bound_inside_the_exists_is_not_flagged() {
    not_flagged(
        "view v(pid id) as select p.name from products p
  where exists (select 1 from notebooks nb join pages g on g.notebook_id = nb.id
                where nb.owner = session.user_id and g.id = :pid)
  order by p.id limit 20 scan (products);",
    );
}

/// Piste sans défaut : l'égalité de session sous un `or` ne lie rien.
#[test]
fn a_session_equality_under_an_or_binds_nothing() {
    flagged(
        "view v(pid id) as select p.name from products p
  where exists (select 1 from notebooks nb join pages g on g.notebook_id = nb.id
                where (nb.owner = session.user_id or nb.slug = 'x') and g.id = :pid)
  order by p.id limit 20 scan (products);",
    );
}

/// Piste sans défaut : un `array` corrélé à une commande d'autrui choisie
/// par le paramètre est signalé.
#[test]
fn an_array_under_a_guessed_order_is_flagged() {
    flagged(
        "view v(oid id) as select o.id,
    array(select p.name from products p where p.id = o.product_id order by p.id limit 10) as names
  from orders o where o.id = :oid order by o.id limit 20;",
    );
}

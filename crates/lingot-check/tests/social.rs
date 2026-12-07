//! Suites de l'essai du réseau social réduit : ce que la vérification
//! accepte, refuse et planifie.
//!
//! 1. Une vue atteinte par une clé unique d'une table jointe
//!    (`/u/{handle}`) : la table jointe est lue une fois, puis la première
//!    table est parcourue dans l'ordre de son index.

use lingot_check::ir::{Access, CExpr, Program};
use lingot_check::report::{access_text, explain, explain_text};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"social\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/social.redb\"\n";

const BASE: &str = "
table profiles (
  id id primary key,
  user_id id not null references auth_user(id) on delete cascade,
  handle text not null,
  org text not null,
  slug text not null,
  city text not null,
  unique (user_id), unique (handle), unique (org, slug)
);
table posts (
  id id primary key,
  author_id id not null references auth_user(id) on delete cascade,
  body text not null,
  created_at timestamp not null default now()
);
page \"/login\" () render \"login.html\";
";

fn src(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    }
}

/// (code, message, correction) de chaque erreur ; chacune a sa correction.
fn errs(extra: &str) -> Vec<(&'static str, String, String)> {
    let res = check(&src(extra));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    assert_eq!(res.program.is_none(), !res.errors.is_empty());
    res.errors.into_iter().map(|e| (e.code, e.message, e.fix)).collect()
}

fn prog(extra: &str) -> Program {
    let res = check(&src(extra));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn plan(p: &Program, view: &str) -> String {
    explain_text(&explain(p, view).unwrap())
}

/// Une seule erreur, de ce code, dont le message et la correction
/// contiennent ces fragments.
#[track_caller]
fn refused(extra: &str, code: &str, message: &str, fix: &str) {
    let e = errs(extra);
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, code, "{e:#?}");
    assert!(e[0].1.contains(message), "{e:#?}");
    assert!(e[0].2.contains(fix), "{e:#?}");
}

// ---- 1. Clé unique d'une table jointe ----

/// Une vue de `posts`, jointe à `profiles`, avec ce `where` et cette fin.
fn joined(name: &str, params: &str, cond: &str, tail: &str) -> String {
    format!(
        "view {name}({params}) as
           select p.id, p.body, p.created_at
           from posts p join profiles a on a.user_id = p.author_id
           where {cond}
           order by p.created_at desc, p.id {tail};
         policy {name}: public;"
    )
}

const DIRECT: &str = "view direct(author_id id) as
  select p.id, p.body, p.created_at from posts p where p.author_id = :author_id
  order by p.created_at desc, p.id page 20;
policy direct: public;";

#[test]
fn a_page_is_reached_by_the_unique_key_of_a_joined_table() {
    let p = prog(&format!(
        "{}\n{DIRECT}",
        joined("user_posts", "handle text", "a.handle = :handle", "page 20")
    ));
    let v = &p.views[p.view("user_posts").unwrap()];
    let q = &v.query;
    assert_eq!((q.page, q.lead(), q.steps.len()), (Some(20), 1, 2));
    assert!(q.sort.is_empty(), "the index serves the order");
    // Le profil d'abord : une ligne au plus, par l'index de sa contrainte.
    let profiles = &p.schema.tables[q.steps[0].table];
    assert_eq!(profiles.name, "profiles");
    match &q.steps[0].access {
        Access::Range {
            index, eq, at_most_one, ..
        } => {
            assert!(*at_most_one && profiles.indexes[*index].unique);
            assert_eq!(eq, &[CExpr::Param(0)]);
        }
        other => panic!("{other:?}"),
    }
    // Puis `posts`, bornée par la colonne de jointure du profil lu.
    let posts = &p.schema.tables[q.steps[1].table];
    let user_id = profiles.col("user_id").unwrap();
    match &q.steps[1].access {
        Access::Range {
            index,
            eq,
            eq_cols,
            at_most_one,
            ..
        } => {
            assert!(!*at_most_one);
            assert_eq!(
                eq,
                &[CExpr::Col {
                    slot: q.steps[0].slot,
                    col: user_id
                }]
            );
            assert_eq!(eq_cols, &[posts.col("author_id").unwrap()]);
            assert_eq!(posts.indexes[*index].name, "author_id+created_at~desc");
        }
        other => panic!("{other:?}"),
    }

    assert_eq!(
        plan(&p, "user_posts"),
        "Policy public
IndexRange profiles using u/profiles/handle where handle = :handle (at most one row)
Lookup IndexRange posts using i/posts/author_id+created_at~desc where author_id = profiles.user_id
Limit 20 per page, cursor on the index key
indexes: i/posts/author_id+created_at~desc, u/profiles/handle
rows read at most: 22
"
    );
    // Comme si la vue avait écrit `where p.author_id = <valeur>` : le même
    // index, et aucun autre n'est déduit pour `posts`.
    let direct = explain(&p, "direct").unwrap();
    assert_eq!(direct.indexes, ["i/posts/author_id+created_at~desc"]);
    assert_eq!(direct.rows_read_bound, Some(21));
    assert_eq!(posts.indexes.len(), 1, "{:?}", posts.indexes);
}

#[test]
fn every_way_to_name_one_joined_row_leads_to_the_same_plan() {
    let tail = "Lookup IndexRange posts using i/posts/author_id+created_at~desc where author_id = profiles.user_id
Limit 20 per page, cursor on the index key
";
    for (params, cond, first) in [
        // Une contrainte à deux colonnes.
        (
            "org text, slug text",
            "a.org = :org and a.slug = :slug",
            "IndexRange profiles using u/profiles/org+slug where org = :org and slug = :slug (at most one row)",
        ),
        // L'ordre des égalités ne compte pas, ni le côté du paramètre.
        (
            "org text, slug text",
            ":slug = a.slug and a.org = :org",
            "IndexRange profiles using u/profiles/org+slug where org = :org and slug = :slug (at most one row)",
        ),
        // Son `id`.
        (
            "profile_id id",
            "a.id = :profile_id",
            "PointGet profiles where id = :profile_id",
        ),
        // Un littéral.
        (
            "",
            "a.handle = 'admin'",
            "IndexRange profiles using u/profiles/handle where handle = 'admin' (at most one row)",
        ),
        // L'appelant.
        (
            "",
            "a.user_id = session.user_id",
            "IndexOnlyRange profiles using u/profiles/user_id where user_id = session.user_id (at most one row)",
        ),
    ] {
        let p = prog(&joined("v", params, cond, "page 20"));
        let text = plan(&p, "v");
        assert!(
            text.starts_with(&format!("Policy public\n{first}\n{tail}")),
            "{cond}: {text}"
        );
        let q = &p.views[0].query;
        assert_eq!((q.lead(), q.sort.len()), (1, 0), "{cond}");
    }
    // Une égalité de plus sur la table jointe reste un filtre du profil lu.
    let p = prog(&joined(
        "v",
        "handle text, city text",
        "a.handle = :handle and a.city = :city",
        "page 20",
    ));
    assert!(plan(&p, "v").contains("(at most one row)\n  Filter profiles.city = :city\nLookup IndexRange posts"));
    // La table jointe écrite la première : la même requête, le même plan.
    let p = prog(
        "view v(handle text) as
           select p.id, p.body from profiles a join posts p on p.author_id = a.user_id
           where a.handle = :handle
           order by p.created_at desc, p.id page 20;
         policy v: public;",
    );
    assert!(plan(&p, "v").contains(&format!("(at most one row)\n{tail}")));
    // Une troisième table, lue une fois par ligne de la page.
    let p = prog(
        "view v(handle text) as
           select p.id, p.body, u.email
           from posts p join profiles a on a.user_id = p.author_id join auth_user u on u.id = p.author_id
           where a.handle = :handle
           order by p.created_at desc, p.id page 20;
         policy v: public;",
    );
    let text = plan(&p, "v");
    assert!(
        text.contains(&format!(
            "{}Lookup PointGet auth_user where id = posts.author_id\n",
            tail.lines().next().unwrap().to_string() + "\n"
        )),
        "{text}"
    );
    // 1 profil, puis 21 lignes de `posts` et autant de comptes.
    assert!(text.ends_with("rows read at most: 43\n"), "{text}");
}

#[test]
fn a_limited_view_reads_its_index_after_the_joined_row() {
    // Sans `page` aussi : plus de tri en mémoire de tous les messages de
    // l'auteur pour n'en rendre que cinq.
    let p = prog(&joined("v", "handle text", "a.handle = :handle", "limit 5"));
    let q = &p.views[0].query;
    assert!(q.sort.is_empty());
    assert_eq!(
        plan(&p, "v"),
        "Policy public
IndexRange profiles using u/profiles/handle where handle = :handle (at most one row)
Lookup IndexRange posts using i/posts/author_id+created_at~desc where author_id = profiles.user_id
Limit 5
indexes: i/posts/author_id+created_at~desc, u/profiles/handle
rows read at most: 7
"
    );
}

#[test]
fn a_joined_table_that_may_give_several_rows_still_refuses_the_page() {
    // Une colonne qui n'est pas unique : plusieurs profils, donc plusieurs
    // parcours ; aucun index ne rend leur réunion triée.
    let several = "the table this view reads row by row (`posts`, written after `from`, is reached from it)";
    refused(
        &joined("v", "city text", "a.city = :city", "page 20"),
        "E0403",
        "cannot be served by an index",
        several,
    );
    // Une partie seulement de la contrainte `unique (org, slug)`.
    refused(
        &joined("v", "org text", "a.org = :org", "page 20"),
        "E0403",
        "cannot be served by an index",
        "order only by columns of `profiles`",
    );
    // Une inégalité sur la clé n'est pas une égalité.
    refused(
        &joined("v", "handle text", "a.handle >= :handle", "page 20"),
        "E0401",
        "",
        "",
    );
    // Jointure à gauche : elle ne retire aucune ligne de `posts`, que rien
    // ne borne alors.
    let e = errs(
        "view v(handle text) as
           select p.id from posts p left join profiles a on a.user_id = p.author_id
           where a.handle = :handle
           order by p.created_at desc, p.id page 20;
         policy v: public;",
    );
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "E0401", "{e:#?}");
    assert!(e[0].1.contains("posts"), "{e:#?}");
    // Le profil lu d'abord, `posts` jointe à gauche : une ligne nulle n'a
    // pas de clé d'index, la page reste refusée.
    refused(
        "view v(handle text) as
           select a.id, p.body from profiles a left join posts p on p.author_id = a.user_id
           where a.handle = :handle
           order by p.created_at desc, p.id page 20;
         policy v: public;",
        "E0403",
        "cannot be served by an index",
        "use `limit n`",
    );
    // Le tri porte sur la table jointe, pas sur celle qui est parcourue.
    refused(
        "view v(handle text) as
           select p.id from posts p join profiles a on a.user_id = p.author_id
           where a.handle = :handle
           order by a.city, p.id page 20;
         policy v: public;",
        "E0403",
        "cannot be served by an index",
        "order only by columns of `posts`, the first table of the view",
    );
}

#[test]
fn the_access_report_is_not_more_permissive() {
    // La vue par `handle` ne lit rien de l'appelant : son constat reste
    // celui d'une vue publique sans borne de compte.
    let p = prog(&format!(
        "{}\n{}",
        joined("user_posts", "handle text", "a.handle = :handle", "page 20"),
        "view mine() as
           select p.id from posts p join profiles a on a.user_id = p.author_id
           where a.user_id = session.user_id
           order by p.created_at desc, p.id page 20;
         policy mine: authenticated;"
    ));
    let text = access_text(&p);
    assert!(
        text.starts_with(
            "view user_posts
  policy: public
  reads:  posts, profiles
  scope:  not scoped by user (all rows the rule admits)
  routes: none (no page, route or download reads it)
view mine
  policy: authenticated
  reads:  posts, profiles
  scope:  profiles.user_id = session.user_id (and their rows in: posts (by author_id))
"
        ),
        "{text}"
    );
}

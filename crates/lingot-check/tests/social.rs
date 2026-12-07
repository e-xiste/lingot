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

// ---- 2. `on delete set null` ----

use lingot_store::OnDelete;

const TOML_OP: &str = "name = \"social\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/social.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

/// Une application faite de ces seules déclarations, avec un opérateur.
fn forum(decls: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML_OP.to_string()),
        files: vec![(
            "app.lingot".into(),
            format!("{decls}\npage \"/login\" () render \"login.html\";"),
        )],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    }
}

fn forum_prog(decls: &str) -> Program {
    let res = check(&forum(decls));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    res.program.unwrap()
}

fn forum_errs(decls: &str) -> Vec<(&'static str, String, String)> {
    let res = check(&forum(decls));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors.into_iter().map(|e| (e.code, e.message, e.fix)).collect()
}

/// `topics`, et `threads` dont `topic_id` suit ce comportement.
fn threads(on_delete: &str) -> String {
    format!(
        "table topics (id id primary key, name text not null);
         table threads (id id primary key, title text not null, topic_id id references topics(id) on delete {on_delete});"
    )
}

#[test]
fn on_delete_set_null_is_a_third_behaviour() {
    let p = forum_prog(&threads("set null"));
    let s = &p.schema;
    let (topics, th) = (s.table("topics").unwrap(), s.table("threads").unwrap());
    let col = s.tables[th].col("topic_id").unwrap();
    assert_eq!(s.tables[th].cols[col].references, Some((topics, OnDelete::SetNull)));
    // La clé étrangère a son index, par lequel les lignes enfants sont
    // retrouvées à la suppression.
    let child = &s.tables[topics].children[0];
    assert_eq!((child.table, child.col, child.on_delete), (th, col, OnDelete::SetNull));
    assert_eq!(s.trees[s.tables[th].indexes[child.index].tree], "i/threads/topic_id");

    // Les trois comportements se distinguent dans l'empreinte ; `cascade`
    // et `restrict` y gardent leur forme d'avant (`true`, `false`).
    let line = |on_delete: &str| {
        let fp = forum_prog(&threads(on_delete)).schema.fingerprint().0;
        fp.lines().find(|l| l.contains("topic_id")).unwrap().to_string()
    };
    let n = topics;
    assert_eq!(line("cascade"), format!("  topic_id Id false Some(({n}, true))"));
    assert_eq!(line("restrict"), format!("  topic_id Id false Some(({n}, false))"));
    assert_eq!(line("set null"), format!("  topic_id Id false Some(({n}, set null))"));
}

#[test]
fn on_delete_set_null_needs_a_nullable_column() {
    let e = forum_errs(
        "table topics (id id primary key, name text not null);
         table threads (id id primary key, topic_id id not null references topics(id) on delete set null);",
    );
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "E0222");
    assert!(
        e[0].1
            .contains("column `topic_id` is `not null` and `on delete set null`"),
        "{e:#?}"
    );
    assert!(
        e[0].2.contains("remove `not null`") && e[0].2.contains("on delete cascade"),
        "{e:#?}"
    );
    // `not null` écrit après la référence : la même erreur.
    let e = forum_errs(
        "table topics (id id primary key, name text not null);
         table threads (id id primary key, topic_id id references topics(id) on delete set null not null);",
    );
    assert_eq!(e.iter().map(|x| x.0).collect::<Vec<_>>(), ["E0222"]);
    // Une table qui se référence elle-même.
    forum_prog("table threads (id id primary key, parent_id id references threads(id) on delete set null);");
    // Ce qui suit `on delete` : l'un des trois, en entier.
    for bad in ["set", "set default", "nullify", "null"] {
        let e = forum_errs(&threads(bad));
        assert_eq!(e[0].0, "E0101", "{bad}: {e:#?}");
        assert!(e[0].2.contains("`on delete set null`"), "{bad}: {e:#?}");
    }
}

#[test]
fn the_access_report_lists_the_tables_a_deletion_sets_to_null() {
    let writes = |tables: &str| {
        let p = forum_prog(&format!(
            "{tables}
             action drop_topic(id id) as begin delete from topics where id = :id; end;
             policy drop_topic: operator;"
        ));
        let text = access_text(&p);
        let block = text
            .split("action drop_topic\n")
            .nth(1)
            .unwrap_or_else(|| panic!("{text}"));
        block
            .lines()
            .find_map(|l| l.strip_prefix("  writes: "))
            .unwrap_or_else(|| panic!("{text}"))
            .to_string()
    };
    assert_eq!(writes(&threads("restrict")), "topics");
    assert_eq!(writes(&threads("cascade")), "threads, topics");
    // La colonne de la table enfant est écrite.
    assert_eq!(writes(&threads("set null")), "threads, topics");
    // La ligne enfant reste : ce qui dépend d'elle n'est pas touché.
    let comments =
        "table comments (id id primary key, thread_id id not null references threads(id) on delete cascade);";
    assert_eq!(
        writes(&format!("{}\n{comments}", threads("set null"))),
        "threads, topics"
    );
    assert_eq!(
        writes(&format!("{}\n{comments}", threads("cascade"))),
        "comments, threads, topics"
    );
    // Au bout d'une cascade, un `set null` est une écriture aussi.
    let notes = "table notes (id id primary key, thread_id id references threads(id) on delete set null);";
    assert_eq!(
        writes(&format!("{}\n{notes}", threads("cascade"))),
        "notes, threads, topics"
    );
}

// ---- 3. `starts_with(texte, préfixe)` ----

/// Une vue publique de `profiles` avec ce `where` et cette fin.
fn people(params: &str, cond: &str, tail: &str) -> String {
    format!(
        "view v({params}) as select a.id, a.handle from profiles a where {cond} {tail};
         policy v: public;"
    )
}

#[test]
fn starts_with_bounds_the_index_like_an_interval() {
    // Sur la colonne du tri, avec un parcours déclaré.
    let p = prog(&people(
        "q text",
        "starts_with(a.handle, :q)",
        "order by a.handle, a.id limit 10 scan (profiles)",
    ));
    assert_eq!(
        plan(&p, "v"),
        "Policy public
IndexRange profiles using u/profiles/handle where starts_with(handle, :q) (declared scan)
Limit 10
indexes: u/profiles/handle
rows read at most: 11
"
    );
    let q = &p.views[0].query;
    match &q.steps[0].access {
        Access::Range { eq, lo, hi, prefix, .. } => {
            assert!(eq.is_empty() && lo.is_none() && hi.is_none());
            assert_eq!(prefix, &Some(CExpr::Param(0)));
        }
        other => panic!("{other:?}"),
    }
    // La condition est toute dans l'accès : aucun filtre ne la rejoue.
    assert!(q.steps[0].on.is_empty() && q.sort.is_empty());

    // Le même plan, les mêmes index qu'un intervalle sur la colonne.
    for (cond, tail) in [
        // Après une égalité : borné, sans `scan`.
        ("a.org = :org and {}", "order by a.slug, a.id limit 10"),
        ("a.org = :org and {}", "order by a.slug desc, a.id limit 10"),
        ("a.org = :org and {}", "order by a.slug, a.id page 10"),
        // Sans tri sur la colonne : l'intervalle choisit quand même l'index.
        ("a.org = :org and {}", "limit 10"),
        ("a.city = :org and {}", "order by a.slug, a.id limit 10"),
        ("{}", "order by a.slug desc, a.id limit 10 scan (profiles)"),
    ] {
        let with = |c: &str| {
            let p = prog(&people("org text, q text, hi text", &cond.replace("{}", c), tail));
            let e = explain(&p, "v").unwrap();
            let shape: Vec<String> = e
                .plan
                .iter()
                .map(|l| l.split(" where ").next().unwrap().to_string())
                .collect();
            let mut trees = p.schema.trees.clone();
            trees.sort();
            (shape, e.indexes, trees, e.plan)
        };
        let prefix = with("starts_with(a.slug, :q)");
        let interval = with("a.slug >= :q and a.slug < :hi");
        assert_eq!(prefix.0, interval.0, "{cond} {tail}");
        assert_eq!(prefix.1, interval.1, "{cond} {tail}");
        assert_eq!(prefix.2, interval.2, "{cond} {tail}");
        assert!(
            prefix
                .3
                .iter()
                .any(|l| l.contains("starts_with(slug, :q)") && l.contains("IndexRange profiles")),
            "{:?}",
            prefix.3
        );
        assert!(!prefix.3.iter().any(|l| l.contains("Filter")), "{:?}", prefix.3);
    }
    // Un littéral, ou une expression qui ne lit pas la ligne.
    for arg in ["'ab'", "lower(:q)", "coalesce(:q, '')"] {
        let p = prog(&people(
            "org text, q text = null",
            &format!("a.org = :org and starts_with(a.slug, {arg})"),
            "order by a.slug, a.id limit 10",
        ));
        let text = plan(&p, "v");
        assert!(
            text.contains("IndexRange profiles using u/profiles/org+slug where org = :org and starts_with(slug, "),
            "{text}"
        );
        assert!(!text.contains("Filter"), "{text}");
    }
}

#[test]
fn starts_with_alone_bounds_nothing() {
    // Comme un intervalle : sans égalité ni `scan`, la table n'est pas
    // bornée (le préfixe peut être vide).
    for cond in ["starts_with(a.handle, :q)", "starts_with(a.handle, 'ab')"] {
        let e = errs(&people("q text", cond, "order by a.handle, a.id limit 10"));
        assert_eq!(e.len(), 1, "{e:#?}");
        assert_eq!(e[0].0, "E0401", "{e:#?}");
        assert!(e[0].2.contains("scan (profiles)"), "{e:#?}");
    }
}

#[test]
fn starts_with_elsewhere_is_a_plain_test() {
    // Sur une expression, ou sur une colonne que le tri n'atteint pas : un
    // filtre.
    for (cond, tail) in [
        (
            "a.org = :org and starts_with(lower(a.slug), :q)",
            "order by a.slug, a.id limit 10",
        ),
        (
            "a.org = :org and starts_with(a.city, :q)",
            "order by a.slug, a.id limit 10",
        ),
        (
            "a.org = :org and starts_with(:q, a.slug)",
            "order by a.slug, a.id limit 10",
        ),
        (
            "a.org = :org and not starts_with(a.slug, :q)",
            "order by a.slug, a.id limit 10",
        ),
        (
            "a.org = :org and (starts_with(a.slug, :q) or a.city = 'x')",
            "order by a.slug, a.id limit 10",
        ),
        // La colonne est déjà fixée par une égalité.
        ("a.org = :org and a.slug = :org and starts_with(a.slug, :q)", "limit 10"),
    ] {
        let p = prog(&people("org text, q text", cond, tail));
        let text = plan(&p, "v");
        assert!(
            text.contains("\n  Filter ") && text.contains("starts_with("),
            "{cond}: {text}"
        );
        assert!(!text.contains("where org = :org and starts_with"), "{cond}: {text}");
    }
    // Une autre inégalité sur la même colonne reste un filtre du parcours.
    let p = prog(&people(
        "org text, q text, after text",
        "a.org = :org and starts_with(a.slug, :q) and a.slug > :after",
        "order by a.slug, a.id limit 10",
    ));
    let text = plan(&p, "v");
    assert!(
        text.contains("where org = :org and starts_with(slug, :q)\n  Filter profiles.slug > :after\n"),
        "{text}"
    );
    // Projection, `check` d'une vue, règle, action, prédicat, fonction.
    prog(
        "predicate official(h text) as starts_with(:h, 'team-');
         function tagged(h text) as starts_with(:h, '#');
         view v(q text) as
           check starts_with(:q, 'a') else 'bad_prefix'
           select a.id, starts_with(a.handle, :q) as hit, official(a.handle) as official, tagged(a.city) as tagged
           from profiles a where a.org = :q order by a.slug, a.id limit 10;
         policy v: public;
         action rename(handle text) as
         begin
           check starts_with(:handle, 'u-') else 'bad_handle';
           update profiles set handle = :handle where user_id = session.user_id;
         end;
         policy rename: authenticated;",
    );
}

#[test]
fn starts_with_takes_two_texts() {
    let view = |call: &str| {
        people(
            "org text, q text, n int",
            &format!("a.org = :org and {call}"),
            "limit 10",
        )
    };
    for (call, code, message) in [
        ("starts_with(a.slug)", "E0204", "starts_with"),
        ("starts_with(a.slug, :q, :q)", "E0204", "starts_with"),
        ("starts_with(a.id, :q)", "E0205", "first argument of `starts_with`"),
        ("starts_with(a.slug, :n)", "E0205", "second argument of `starts_with`"),
        ("starts_with(a.slug, null)", "E0205", "second argument of `starts_with`"),
        ("starts_with(a.slug, :q) = 1", "E0205", ""),
    ] {
        let e = errs(&view(call));
        assert_eq!(e.len(), 1, "{call}: {e:#?}");
        assert_eq!(e[0].0, code, "{call}: {e:#?}");
        assert!(e[0].1.contains(message), "{call}: {e:#?}");
    }
    // Le nom est celui d'une fonction intégrée.
    let e = errs("predicate starts_with(a text) as :a = 'x';");
    assert_eq!(e[0].0, "E0207", "{e:#?}");
    // Une fonction inconnue cite `starts_with` parmi celles qui existent.
    let e = errs(&view("begins_with(a.slug, :q)"));
    assert_eq!(e[0].0, "E0204", "{e:#?}");
    assert!(e[0].2.contains("`starts_with(text, prefix)`"), "{e:#?}");
}

//! Rapport du testeur n° 63 (11 décembre 2026), côté vérificateur.
//!
//! - m13 : la note sur une vue sans le prédicat des autres voit une garde
//!   écrite du seul côté joint d'un `left join` ; `unguarded (T)` déclaré
//!   sur une vue qui garde déjà `T` est signalé.
//! - m7 : un nombre de `lingot.toml` s'écrit avec des `_`.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"r63\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/r.redb\"\n";

const POSTS: &str = "
table posts (id id primary key, author_id id not null default session.user_id references auth_user(id) on delete cascade, body text not null, private bool not null default false, tag text);
table follows (id id primary key, follower_id id not null references auth_user(id) on delete cascade, followee_id id not null references auth_user(id) on delete cascade, unique (follower_id, followee_id));
predicate can_see(author_id id, private bool) as
  :private = false or :author_id = session.user_id or exists (select 1 from follows f where f.followee_id = :author_id and f.follower_id = session.user_id);
view feed() as select p.id, p.body from posts p where can_see(p.author_id, p.private) order by p.id desc page 20 scan (posts);
policy feed: public;
view by_author(author_id id) as select p.id, p.body from posts p where p.author_id = :author_id and can_see(p.author_id, p.private) order by p.id desc page 20;
policy by_author: public;
";

fn program_with(toml: &str, extra: &str) -> lingot_check::ir::Program {
    let src = SourceSet {
        toml: Some(toml.into()),
        files: vec![("app.lingot".into(), format!("{POSTS}{extra}"))],
        ..Default::default()
    };
    let r = check(&src);
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

fn program(extra: &str) -> lingot_check::ir::Program {
    program_with(TOML, extra)
}

/// (vue, prédicat) de chaque note.
fn notes(extra: &str) -> Vec<(String, String)> {
    program(extra)
        .unguarded
        .iter()
        .map(|u| (u.view.clone(), u.predicate.clone()))
        .collect()
}

#[test]
fn m13_a_guard_on_the_joined_side_of_a_left_join_does_not_guard_the_kept_side() {
    // Toutes les lignes de `p` sortent : la garde ne filtre que `q`.
    let left = "view leak() as select p.id, p.body from posts p left join posts q on q.id = p.id and can_see(q.author_id, q.private) order by p.id limit 20 scan (posts);\npolicy leak: public;\n";
    assert_eq!(notes(left), vec![("leak".to_string(), "can_see".to_string())]);
    // La même jointure, interne : les lignes de `p` sans jumeau gardé
    // tombent. Pas de note (règle du rapport n° 62, inchangée).
    let inner = left.replace("left join", "join");
    assert_eq!(notes(&inner), Vec::new());
    // Externe, avec la garde aussi sur `p` : rien à dire.
    let both = left.replace(
        "order by p.id limit 20",
        "where can_see(p.author_id, p.private) order by p.id limit 20",
    );
    assert_eq!(notes(&both), Vec::new());
    // L'alias joint par un `left join` sans garde, la table gardée à
    // gauche : la lecture de droite est nue.
    let right = "view pairs() as select p.id, q.body from posts p left join posts q on q.author_id = p.author_id where can_see(p.author_id, p.private) order by p.id limit 20 scan (posts);\npolicy pairs: public;\n";
    assert_eq!(notes(right), vec![("pairs".to_string(), "can_see".to_string())]);
}

#[test]
fn m13_an_unguarded_declaration_that_is_not_needed_is_reported() {
    // Vue gardée par le prédicat des autres.
    let guarded = "view extra() as select p.id, p.body from posts p where can_see(p.author_id, p.private) order by p.id limit 20 scan (posts);\npolicy extra: public unguarded (posts);\n";
    let p = program(guarded);
    assert_eq!(p.unguarded, Vec::new());
    assert_eq!(p.unguarded_unneeded, vec![("extra".to_string(), "posts".to_string())]);
    let said = lingot_check::report::unneeded_unguarded_notes(&p);
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with("view `extra` declares `unguarded (posts)`, but each of its reads of `posts` is guarded")
            && said[0].contains("remove `posts` from `unguarded`"),
        "{}",
        said[0]
    );
    // Vue bornée au compte.
    let mine = "view mine() as select p.id, p.body from posts p where p.author_id = session.user_id order by p.id limit 20;\npolicy mine: authenticated unguarded (posts);\n";
    assert_eq!(
        program(mine).unguarded_unneeded,
        vec![("mine".to_string(), "posts".to_string())]
    );
    // La déclaration qui sert n'est pas signalée.
    let trends = "view trends() as select p.tag, count(*) as n from posts p where p.tag is not null group by p.tag order by p.tag limit 20 scan (posts);\npolicy trends: public unguarded (posts);\n";
    let p = program(trends);
    assert_eq!((p.unguarded.len(), p.unguarded_unneeded.len()), (0, 0));
    // Ni celle d'un `left join` gardé d'un seul côté.
    let left = "view leak() as select p.id, p.body from posts p left join posts q on q.id = p.id and can_see(q.author_id, q.private) order by p.id limit 20 scan (posts);\npolicy leak: public unguarded (posts);\n";
    let p = program(left);
    assert_eq!((p.unguarded.len(), p.unguarded_unneeded.len()), (0, 0));
}

#[test]
fn m7_a_number_of_the_configuration_takes_underscores() {
    let toml = format!("{TOML}[extensions]\nfuel = 1_000_000_000\ntransaction_fuel = 200_000_000\n");
    let p = program_with(&toml, "");
    assert_eq!(
        (p.config.ext.fuel, p.config.ext.transaction_fuel),
        (1_000_000_000, 200_000_000)
    );
    // Un `_` mal placé reste refusé, avec la clé nommée.
    for bad in ["_1000", "1000_", "1__000", "1_000_"] {
        let toml = format!("{TOML}[extensions]\nfuel = {bad}\n");
        let r = check(&SourceSet {
            toml: Some(toml),
            files: vec![("app.lingot".into(), POSTS.into())],
            ..Default::default()
        });
        assert!(
            r.errors.iter().any(|e| e.code == "E0130" && e.message.contains("fuel")),
            "{bad}: {:#?}",
            r.errors
        );
    }
}

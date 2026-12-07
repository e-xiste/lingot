//! Écritures par lots (`in batches`) : ce que le compilateur accepte, ce
//! qu'il refuse et avec quel code, et ce que disent `explain` et `access`.

use lingot_check::ir::CStmt;
use lingot_check::{SourceSet, check, report};

const TOML: &str = "name = \"social\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/social.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
table follows (
  id id primary key,
  follower_id id not null references auth_user(id) on delete cascade,
  followee_id id not null references auth_user(id) on delete cascade,
  unique (followee_id, follower_id)
);
table posts (
  id id primary key,
  author_id id not null references auth_user(id) on delete cascade,
  body text not null,
  rank int not null default 0,
  deleted bool not null default false
);
table likes (
  id id primary key,
  post_id id not null references posts(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade
);
table feed (
  id id primary key,
  owner_id id not null references auth_user(id) on delete cascade,
  post_id id not null references posts(id) on delete cascade,
  created_at timestamp not null,
  unique (owner_id, post_id)
);
table log (
  id id primary key,
  owner_id id not null references auth_user(id) on delete cascade,
  post_id id not null
);
table counts (
  id id primary key,
  owner_id id not null references auth_user(id) on delete cascade,
  n int not null
);
page \"/login\" () render \"login.html\";
";

fn source(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), "<p>login</p>".into())],
        ..Default::default()
    }
}

/// Codes des erreurs ; chacune porte une position et une correction.
fn codes(extra: &str) -> Vec<&'static str> {
    let res = check(&source(extra));
    for e in &res.errors {
        assert!(!e.fix.is_empty() && !e.message.is_empty(), "{e:?}");
        assert!(e.line > 0 && e.column > 0, "{e:?}");
    }
    res.errors.iter().map(|e| e.code).collect()
}

fn refused(code: &str, extra: &str) {
    let got = codes(extra);
    assert_eq!(got, [code], "{extra}");
}

/// Une action `publish` dont le corps est `body`, réservée à l'opérateur :
/// les règles d'écriture (E0305) ne sont pas le sujet de ces tests.
fn op(body: &str) -> String {
    format!("action run(post_id id, who id) as\nbegin\n{body}\nend;\npolicy run: operator;")
}

const PUBLISH: &str = "
action publish(body text) as
begin
  let post_id = insert into posts (author_id, body) values (session.user_id, :body) returning id;
  insert into feed (owner_id, post_id, created_at)
    select f.follower_id, :post_id, now() from follows f where f.followee_id = session.user_id
    on conflict do nothing
    in batches;
  return :post_id as id;
end;
policy publish: authenticated;
action delete_post(post_id id) as
begin
  update posts set deleted = true where id = :post_id and author_id = session.user_id;
  delete from likes where post_id = :post_id in batches;
  delete from posts where id = :post_id and author_id = session.user_id in batches;
end;
policy delete_post: authenticated unscoped (likes);
";

#[test]
fn the_fan_out_and_the_batched_deletes_compile() {
    let res = check(&source(PUBLISH));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let publish = &p.actions[p.action("publish").unwrap()];
    assert!(publish.batched());
    // L'instruction lit `post_id` (une variable `let`) et rien d'autre.
    let batch = publish.stmts.iter().find_map(|s| s.batch()).unwrap();
    let read: Vec<&str> = batch
        .reads
        .iter()
        .map(|&i| publish.value_def(i).unwrap().name.as_str())
        .collect();
    assert_eq!(read, ["post_id"]);
    assert_ne!(batch.print, 0);
    // Le parcours suit un curseur ; une ligne atteinte par sa clé n'en a pas.
    let paged: Vec<bool> = p.actions[p.action("delete_post").unwrap()]
        .stmts
        .iter()
        .filter(|s| s.batch().is_some())
        .map(|s| match s {
            CStmt::Delete { query, .. } => query.page.is_some(),
            _ => panic!("not a delete"),
        })
        .collect();
    assert_eq!(paged, [true, false]);
    // L'erreur du plafond fait partie des codes de l'action.
    assert!(
        publish.error_codes.iter().any(|c| c == "batches_backlog"),
        "{:?}",
        publish.error_codes
    );
}

#[test]
fn write_rules_are_those_of_the_same_statement_without_in_batches() {
    // Sans `unscoped (likes)`, E0305 : comme l'instruction ordinaire.
    let plain = PUBLISH.replace(" unscoped (likes)", "");
    assert_eq!(codes(&plain), ["E0305"]);
    assert_eq!(codes(&plain.replace(" in batches;", ";")), ["E0305"]);
}

#[test]
fn in_batches_is_refused_where_it_has_no_meaning() {
    // `insert ... values` : une seule ligne.
    refused(
        "E0901",
        &op("insert into log (owner_id, post_id) values (:who, :post_id) in batches;"),
    );
    // Le compte n'existe pas encore quand l'action rend.
    refused(
        "E0901",
        &op("let n = delete from likes where post_id = :post_id in batches;"),
    );
    refused(
        "E0901",
        &op("let n = update posts set deleted = true where author_id = :who in batches;"),
    );
    // Hors d'une action.
    refused(
        "E0901",
        "view mine() as select p.id from posts p where p.author_id = session.user_id limit 10 in batches;\npolicy mine: authenticated;",
    );
    refused(
        "E0901",
        &op("let n = select count(*) from likes l where l.post_id = :post_id in batches;"),
    );
}

#[test]
fn a_statement_that_no_cursor_can_walk_is_refused() {
    let insert = |select: &str| op(&format!("insert into log (owner_id, post_id) {select} in batches;"));
    // `limit`.
    refused(
        "E0902",
        &insert("select f.follower_id, :post_id from follows f where f.followee_id = :who limit 10"),
    );
    // Agrégat.
    refused(
        "E0902",
        &op(
            "insert into counts (owner_id, n) select :who, count(*) from follows f where f.followee_id = :who in batches;",
        ),
    );
    // `group by`.
    refused(
        "E0902",
        &op(
            "insert into counts (owner_id, n) select f.follower_id, count(*) from follows f where f.followee_id = :who group by f.follower_id in batches;",
        ),
    );
    // Tri que l'index ne donne pas.
    refused(
        "E0902",
        &insert(
            "select f.follower_id, p.id from follows f join posts p on p.id = :post_id where f.followee_id = :who order by p.body, f.id",
        ),
    );
    // `generate_series`.
    refused(
        "E0902",
        &op("insert into counts (owner_id, n) select :who, g.value from generate_series(1, 10) g in batches;"),
    );
    // Jointure qui rend plusieurs lignes par ligne parcourue.
    refused(
        "E0902",
        &insert(
            "select f.follower_id, p.id from follows f join posts p on p.author_id = f.followee_id where f.followee_id = :who",
        ),
    );
    // La table écrite est aussi lue : le parcours verrait ses propres lignes.
    refused(
        "E0902",
        &insert("select l.owner_id, l.post_id from log l where l.owner_id = :who"),
    );
}

#[test]
fn a_join_that_gives_one_row_per_walked_row_is_accepted() {
    let got = codes(&op(
        "insert into log (owner_id, post_id) select f.follower_id, p.id from follows f join posts p on p.id = :post_id where f.followee_id = :who in batches;",
    ));
    assert!(got.is_empty(), "{got:?}");
}

#[test]
fn an_update_that_moves_the_rows_it_walks_is_refused() {
    // Parcours par l'index (author_id, rank) : `rank` y déplace la ligne.
    let view = "view ranked(a id) as select p.id from posts p where p.author_id = :a order by p.rank, p.id limit 10;\npolicy ranked: public;\n";
    refused(
        "E0903",
        &format!(
            "{view}{}",
            op("update posts set rank = rank + 1 where author_id = :who and rank >= 0 in batches;")
        ),
    );
    // Une colonne hors de la clé parcourue : accepté.
    let got = codes(&format!(
        "{view}{}",
        op("update posts set deleted = true where author_id = :who and rank >= 0 in batches;")
    ));
    assert!(got.is_empty(), "{got:?}");
    // Une colonne fixée par une égalité : la ligne sort du parcours, le
    // curseur ne la retrouve pas. Accepté.
    let got = codes(&op(
        "update posts set author_id = :post_id where author_id = :who in batches;",
    ));
    assert!(got.is_empty(), "{got:?}");
}

#[test]
fn an_insert_into_a_unique_table_needs_on_conflict_do_nothing() {
    let insert = |tail: &str| {
        op(&format!(
            "insert into feed (owner_id, post_id, created_at) select f.follower_id, :post_id, now() from follows f where f.followee_id = :who{tail} in batches;"
        ))
    };
    refused("E0904", &insert(""));
    let got = codes(&insert(" on conflict do nothing"));
    assert!(got.is_empty(), "{got:?}");
    // `in batches` vient en dernier.
    let wrong = op(
        "insert into feed (owner_id, post_id, created_at) select f.follower_id, :post_id, now() from follows f where f.followee_id = :who in batches on conflict do nothing;",
    );
    assert_eq!(codes(&wrong).len(), 1);
}

#[test]
fn the_fingerprint_follows_the_statement_and_its_tables() {
    let print = |src: &str| {
        let res = check(&source(src));
        assert!(res.errors.is_empty(), "{:#?}", res.errors);
        let p = res.program.unwrap();
        let a = &p.actions[p.action("publish").unwrap()];
        a.stmts.iter().find_map(|s| s.batch()).unwrap().print
    };
    let base = print(PUBLISH);
    // La même source : la même empreinte.
    assert_eq!(base, print(PUBLISH));
    // Une autre action à côté, une vue de plus : l'instruction est la même.
    assert_eq!(
        base,
        print(&format!(
            "view v() as select p.id from posts p where p.author_id = session.user_id limit 5;\npolicy v: authenticated;\n{PUBLISH}"
        ))
    );
    // Un filtre de plus, une valeur de plus : une autre instruction.
    assert_ne!(
        base,
        print(&PUBLISH.replace(
            "where f.followee_id = session.user_id",
            "where f.followee_id = session.user_id and f.follower_id <> session.user_id"
        ))
    );
    assert_ne!(
        base,
        print(&PUBLISH.replace(":post_id, now()", ":post_id, now() + interval '1 hour'"))
    );
    // Une instruction de plus avant elle : son rang change.
    assert_ne!(
        base,
        print(&PUBLISH.replace("  let post_id", "  check :body <> '' else 'empty';\n  let post_id"))
    );
}

#[test]
fn explain_and_access_say_which_writes_are_batched() {
    let res = check(&source(PUBLISH));
    let p = res.program.unwrap();
    let e = report::explain_action(&p, "publish").unwrap();
    let plan = e.plan.join("\n");
    assert!(
        plan.contains("Insert into feed from select in batches: the first in the action, the rest after it commits (at most 1000 rows and 20 ms per batch, cursor on the index key)"),
        "{plan}"
    );
    let e = report::explain_action(&p, "delete_post").unwrap();
    let plan = e.plan.join("\n");
    assert!(plan.contains("Delete from likes in batches"), "{plan}");
    assert!(
        plan.contains(
            "Delete from posts in batches: the first in the action, the rest after it commits (at most one row)"
        ),
        "{plan}"
    );
    // L'`update` ordinaire n'est pas dit par lots.
    assert!(plan.lines().any(|l| l.trim() == "Update posts"), "{plan}");
    assert!(report::explain_action(&p, "nope").is_none());

    let access = report::access(&p);
    let publish = access.iter().find(|e| e.name == "publish").unwrap();
    assert!(publish.writes.contains(&"feed".to_string()), "{:?}", publish.writes);
    assert_eq!(publish.batched, ["feed"]);
    let text = report::access_text(&p);
    assert!(
        text.contains("batches: feed (written in batches: the first in the action, the rest after it commits)"),
        "{text}"
    );
    let json = report::access_json(&p);
    assert!(json.contains("\"batches\":[\"feed\"]"), "{json}");
    assert!(json.contains("\"batches\":[\"likes\",\"posts\"]"), "{json}");
}

#[test]
fn scheduled_actions_and_effect_callbacks_may_write_in_batches() {
    let got = codes(
        "effect notify(post_id id) as get \"https://example.com/notify\" retry 1
  then notified(post_id => :post_id);
action notified(post_id id) as
begin
  delete from likes where post_id = :post_id in batches;
end;
policy notified: operator;
action nightly() as
begin
  delete from posts where deleted = true in batches;
end;
policy nightly: operator;
schedule nightly every interval '1 hour';",
    );
    assert!(got.is_empty(), "{got:?}");
}

/// Rapport n° 23 : une vue triée par une colonne que l'`update` modifie
/// faisait naître l'index que ses lots suivaient, et l'instruction était
/// refusée (E0903) pour une cause située ailleurs.
#[test]
fn a_batched_update_follows_an_index_that_carries_no_column_it_sets() {
    use lingot_check::ir::Access;
    let update = "action demote() as\nbegin\n  update posts set rank = rank - 1, deleted = true where author_id = session.user_id in batches;\nend;\npolicy demote: authenticated;\n";
    let view = "view ranked() as select p.id, p.rank from posts p where p.author_id = session.user_id order by p.rank, p.deleted, p.id page 20;\npolicy ranked: authenticated;\n";
    for extra in [update.to_string(), format!("{view}{update}"), format!("{update}{view}")] {
        let res = check(&source(&extra));
        assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
        let p = res.program.unwrap();
        let demote = &p.actions[p.action("demote").unwrap()];
        let Some(CStmt::Update { table, query, sets, .. }) = demote.stmts.iter().find(|s| s.batch().is_some()) else {
            panic!("no batched update");
        };
        let Access::Range { index, eq, .. } = &query.steps[0].access else {
            panic!("not an index walk: {:?}", query.steps[0].access);
        };
        // Après le préfixe d'égalités, aucune colonne modifiée.
        let followed = &p.schema.tables[*table].indexes[*index];
        let after: Vec<usize> = followed.cols[eq.len()..].iter().map(|k| k.col).collect();
        assert!(
            after.iter().all(|c| sets.iter().all(|(set, _)| set != c)),
            "{extra}\nfollows {}",
            followed.name
        );
        // La vue garde son index trié.
        if let Some(v) = p.views.iter().find(|v| v.name == "ranked") {
            let Access::Range { index, .. } = &v.query.steps[0].access else {
                panic!("the view does not use an index");
            };
            assert_eq!(p.schema.tables[*table].indexes[*index].name, "author_id+rank+deleted");
        }
    }
    // Une contrainte `unique` dont l'instruction modifie la seconde colonne :
    // l'index suivi ne porte que la première.
    let got = codes(
        "action regroup(who id) as\nbegin\n  update follows set follower_id = :who where followee_id = session.user_id in batches;\nend;\npolicy regroup: authenticated;",
    );
    assert!(got.is_empty(), "{got:?}");
    // Le `where` lui-même borne la colonne modifiée : toujours refusé, avec
    // ou sans la vue.
    for view in ["", view] {
        refused(
            "E0903",
            &format!(
                "{view}action demote() as\nbegin\n  update posts set rank = rank - 1 where author_id = session.user_id and rank > 3 in batches;\nend;\npolicy demote: authenticated;"
            ),
        );
    }
}

/// Le cas inverse : l'empreinte d'une instruction couvre les index de ses
/// tables. Une vue qui en fait naître un change l'empreinte : un travail en
/// attente est clos, jamais poursuivi avec le curseur d'un autre index.
#[test]
fn a_new_index_on_a_table_changes_the_fingerprint_of_its_batched_statements() {
    let update = "action demote() as\nbegin\n  update posts set deleted = true where author_id = session.user_id in batches;\nend;\npolicy demote: authenticated;\n";
    let view = "view ranked() as select p.id, p.rank from posts p where p.author_id = session.user_id order by p.rank, p.id page 20;\npolicy ranked: authenticated;\n";
    let print = |extra: &str| {
        let res = check(&source(extra));
        assert!(res.errors.is_empty(), "{:#?}", res.errors);
        let p = res.program.unwrap();
        let a = &p.actions[p.action("demote").unwrap()];
        a.stmts.iter().find_map(|s| s.batch()).unwrap().print
    };
    assert_ne!(print(update), print(&format!("{update}{view}")));
    // Une vue qui n'ajoute aucun index à la table ne change rien.
    let plain = "view mine() as select p.id from posts p where p.author_id = session.user_id limit 10;\npolicy mine: authenticated;\n";
    assert_eq!(print(update), print(&format!("{update}{plain}")));
}

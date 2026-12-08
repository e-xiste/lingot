//! Historique par ligne (8 décembre 2026) : `table t (...) with history;`,
//! lu par `from history(t) h where h.row_id = :p` dans une vue dont la
//! règle contrôle `:p` pour `t`. Tout autre usage est E0224, avec une
//! correction.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"hist\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/a.redb\"\n[operator]\ntoken_env = \"TEST_TOKEN\"\nheader = \"X-Test-Token\"\n";

const BASE: &str = "
table books (
  id id primary key,
  owner id not null default session.user_id references auth_user(id) on delete cascade,
  name text not null
);
table members (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  user_id id not null references auth_user(id) on delete cascade,
  unique (book_id, user_id)
);
table notes (
  id id primary key,
  book_id id not null references books(id) on delete cascade,
  title text not null,
  doc file
) with history;
predicate owns(b id) as exists (select 1 from books x where x.id = :b and x.owner = session.user_id);
predicate can_note(n id) as
  exists (select 1 from notes x join members m on m.book_id = x.book_id
          where x.id = :n and m.user_id = session.user_id);

action new_book(name text) as
begin
  let b = insert into books (name) values (:name) returning id;
  insert into members (book_id, user_id) values (:b, session.user_id);
  return :b as id;
end;
policy new_book: authenticated;

action share(book_id id, who id) as
begin
  insert into members (book_id, user_id) values (:book_id, :who) on conflict do nothing;
end;
policy share: owns(:book_id);

action add_note(book_id id, title text) as
begin
  let n = insert into notes (book_id, title) values (:book_id, :title) returning id;
  return :n as id;
end;
policy add_note: exists (select 1 from members m where m.book_id = :book_id and m.user_id = session.user_id);

action rename(id id, title text) as
begin
  update notes set title = :title where id = :id;
end;
policy rename: can_note(:id);

page \"/login\" () render \"login.html\";
";

const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";

fn app(extra: &str) -> SourceSet {
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    }
}

#[track_caller]
fn ok(extra: &str) -> lingot_check::ir::Program {
    let res = check(&app(extra));
    assert!(res.errors.is_empty(), "{extra}\n{:#?}", res.errors);
    res.program.unwrap()
}

#[track_caller]
fn refused(extra: &str, code: &str, part: &str) -> lingot_syntax::Diagnostic {
    let res = check(&app(extra));
    assert!(res.program.is_none(), "{extra}");
    for e in &res.errors {
        assert!(!e.fix.is_empty() && e.line > 0, "{e:?}");
    }
    res.errors
        .iter()
        .find(|e| e.code == code && e.message.contains(part))
        .unwrap_or_else(|| panic!("{code} {part}\n{extra}\n{:#?}", res.errors))
        .clone()
}

const HISTORY: &str = "
view note_history(id id) as
  select h.id, h.at, h.kind, h.action, h.author, u.email, h.title, file_name(h.doc) as doc
  from history(notes) h
  left join auth_user u on u.id = h.author
  where h.row_id = :id
  order by h.id desc
  page 20;
";

#[test]
fn a_declared_history_is_a_table_read_by_its_row() {
    let p = ok(&format!("{HISTORY}policy note_history: can_note(:id);"));
    let notes = p.schema.table("notes").unwrap();
    let h = p.schema.table("history(notes)").unwrap();
    assert_eq!(p.schema.tables[notes].history, Some(h));
    let names: Vec<&str> = p.schema.tables[h].cols.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "id", "row_id", "at", "author", "action", "kind", "book_id", "title", "doc"
        ]
    );
    // Aucune contrainte : ni référence, ni `not null` sur les colonnes de
    // la table, ni `unique`.
    let t = &p.schema.tables[h];
    assert!(t.cols.iter().all(|c| c.references.is_none()));
    assert!(t.cols[6..].iter().all(|c| !c.not_null));
    assert!(t.indexes.iter().all(|i| !i.unique));
    // L'index qui sert la vue commence par `row_id`.
    assert!(t.indexes.iter().any(|i| i.cols[0].col == 1), "{:?}", t.indexes);
    // Les autres tables n'ont pas d'historique.
    assert_eq!(p.schema.tables[p.schema.table("books").unwrap()].history, None);
}

#[test]
fn the_policy_must_control_the_row() {
    for rule in [
        "authenticated",
        "public",
        // Le livre, pas la note : `:id` n'est pas contrôlé pour `notes`.
        "owns(:id)",
        // Une branche sans contrôle.
        "can_note(:id) or session.user_id is not null",
    ] {
        let e = refused(
            &format!("{HISTORY}policy note_history: {rule};"),
            "E0224",
            "does not control `:id` for `notes`",
        );
        assert!(
            e.fix
                .contains("policy note_history: exists (select 1 from notes x join <members>"),
            "{e:?}"
        );
    }
    // L'opérateur n'a pas d'utilisateur à contrôler.
    ok("view all_history(id id) as
      select h.id, h.kind from history(notes) h where h.row_id = :id order by h.id desc page 50;
    policy all_history: operator;
    expose view all_history as get \"/_test/history/{id}\";");
}

#[test]
fn the_proposed_policy_compiles_where_the_table_has_an_owner() {
    let src = "
view book_history(id id) as
  select h.id, h.name from history(books) h where h.row_id = :id order by h.id desc page 20;
policy book_history: authenticated;";
    // `books` n'a pas d'historique : d'abord le déclarer.
    let e = refused(src, "E0224", "table `books` has no history");
    assert!(e.fix.contains("table books (...) with history;"), "{e:?}");
    let with = BASE.replace(
        "  name text not null\n);\ntable members",
        "  name text not null\n) with history;\ntable members",
    );
    let set = |extra: &str| SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{with}\n{extra}"))],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    };
    let res = check(&set(src));
    let e = res.errors.iter().find(|e| e.code == "E0224").expect("refused");
    let fix = e.fix.split('`').nth(1).unwrap();
    assert_eq!(
        fix,
        "policy book_history: exists (select 1 from books x where x.id = :id and x.owner = session.user_id);"
    );
    let res = check(&set(&src.replace("policy book_history: authenticated;", fix)));
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

#[test]
fn a_history_is_read_one_row_at_a_time() {
    // Par l'auteur : pas par la ligne.
    let e = refused(
        "view mine(id id) as select h.id from history(notes) h where h.author = session.user_id order by h.id desc page 20;
         policy mine: authenticated;",
        "E0224",
        "without `h.row_id = :<parameter>`",
    );
    assert!(e.fix.contains("where h.row_id = :id"), "{e:?}");
    // Sans condition : un parcours complet, refusé avant tout.
    let res = check(&app(
        "view all(id id) as select h.id from history(notes) h order by h.id desc page 20;
         policy all: can_note(:id);",
    ));
    assert!(res.program.is_none());
    assert!(
        res.errors.iter().any(|e| e.code == "E0401" || e.code == "E0224"),
        "{:#?}",
        res.errors
    );
    // L'opérateur non plus ne parcourt pas un historique.
    refused(
        "view all(id id) as select h.id from history(notes) h order by h.id desc limit 20;
         policy all: operator;
         expose view all as get \"/_test/all\";",
        "E0224",
        "without `h.row_id",
    );
    // Une égalité avec une constante ne désigne pas une ligne ; la
    // correction nomme `row_id`, jamais `scan (...)`.
    let e = refused(
        "view one(id id) as select h.id from history(notes) h where h.row_id = 1 and h.kind = 'insert' order by h.id desc page 20;
         policy one: can_note(:id);",
        "E0401",
        "history(notes)",
    );
    assert!(e.fix.contains("`h.row_id = :id`") && !e.fix.contains("scan ("), "{e:?}");
    // Une entrée désignée par sa clé et sa ligne : admise.
    ok(
        "view entry(id id, e id) returns one as select h.kind from history(notes) h where h.row_id = :id and h.id = :e;
        policy entry: can_note(:id);",
    );
    // Par sa clé seule : non.
    refused(
        "view entry(id id, e id) returns one as select h.kind from history(notes) h where h.id = :e;
         policy entry: can_note(:id);",
        "E0224",
        "without `h.row_id",
    );
}

#[test]
fn a_history_is_only_the_first_table_of_a_view() {
    let cases = [
        // Jointure.
        "view v(id id) as select n.id from notes n join history(notes) h on h.row_id = n.id where n.id = :id limit 10;
         policy v: can_note(:id);",
        // Sous-requête.
        "view v(id id) as select n.id, array(select h.kind from history(notes) h where h.row_id = n.id order by h.id limit 10) as k
         from notes n where n.id = :id limit 10;
         policy v: can_note(:id);",
        // `exists`.
        "view v(id id) as select n.id from notes n where n.id = :id and exists (select 1 from history(notes) h where h.row_id = n.id) limit 10;
         policy v: can_note(:id);",
        // Règle.
        "view v(id id) as select n.id from notes n where n.id = :id limit 10;
         policy v: exists (select 1 from history(notes) h where h.row_id = :id and h.author = session.user_id);",
        // Action.
        "action a(id id) as begin
           let k = select count(*) from history(notes) h where h.row_id = :id;
         end;
         policy a: can_note(:id);",
    ];
    for src in cases {
        let e = refused(src, "E0224", "is read only as the first table of a view");
        assert!(e.fix.contains("from history(notes) h where h.row_id = :id"), "{e:?}");
    }
    // Rien ne l'écrit : le nom ne se lit pas comme une table d'écriture.
    let res = check(&app(
        "action w(id id) as begin delete from history(notes) where row_id = :id; end; policy w: can_note(:id);",
    ));
    assert!(res.program.is_none());
}

#[test]
fn no_history_for_accounts_or_a_missing_table() {
    let e = refused(
        "view v(id id) as select h.id from history(auth_user) h where h.row_id = :id order by h.id page 10;
         policy v: :id = session.user_id;",
        "E0224",
        "table `auth_user` has no history",
    );
    assert!(e.fix.contains("`auth_user` keeps no history"), "{e:?}");
    let e = refused(
        "view v(id id) as select h.id from history(nope) h where h.row_id = :id order by h.id page 10;
         policy v: authenticated;",
        "E0224",
        "table `nope` has no history",
    );
    assert!(e.fix.contains("histories declared: history(notes)"), "{e:?}");
}

#[test]
fn a_history_column_name_is_not_a_column_of_the_table() {
    for col in ["kind", "author", "row_id", "at", "action"] {
        let res = check(&SourceSet {
            toml: Some(TOML.to_string()),
            files: vec![(
                "app.lingot".into(),
                format!(
                    "table t (id id primary key, {col} text) with history;\npage \"/login\" () render \"login.html\";"
                ),
            )],
            templates: vec![("login.html".to_string(), LOGIN.to_string())],
            ..Default::default()
        });
        let e = res.errors.iter().find(|e| e.code == "E0224").expect(col);
        assert!(e.message.contains(&format!("`{col}`")), "{e:?}");
        assert!(e.fix.contains("remove `with history`"), "{e:?}");
    }
    // `with` n'a qu'une suite.
    let res = check(&SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![(
            "app.lingot".into(),
            "table t (id id primary key) with audit;\npage \"/login\" () render \"login.html\";".into(),
        )],
        templates: vec![("login.html".to_string(), LOGIN.to_string())],
        ..Default::default()
    });
    assert!(
        res.errors.iter().any(|e| e.fix.contains("with history")),
        "{:#?}",
        res.errors
    );
}

#[test]
fn a_token_is_never_kept_in_a_history() {
    for body in [
        "let t = random_token(); insert into notes (book_id, title) values (:book_id, :t);",
        "let t = random_token(); let u = 'x' || :t; insert into notes (book_id, title) values (:book_id, :u);",
        "let t = random_token(); update notes set title = :t where book_id = :book_id;",
    ] {
        let e = refused(
            &format!(
                "action tok(book_id id) as begin {body} end; policy tok: exists (select 1 from members m where m.book_id = :book_id and m.user_id = session.user_id);"
            ),
            "E0224",
            "writes a value from `random_token()` into `notes.title`",
        );
        assert!(e.fix.contains("table without history"), "{e:?}");
    }
}

#[test]
fn a_file_of_a_history_keeps_no_content() {
    let e = refused(
        "view f(id id, e id) returns one as select h.doc from history(notes) h where h.row_id = :id and h.id = :e;
         policy f: can_note(:id);",
        "E0224",
        "projects a `file` column of `history(notes)`",
    );
    assert!(e.fix.contains("file_name(h.<column>)"), "{e:?}");
}

#[test]
fn migrate_names_a_history_only_to_drop_it() {
    // `drop table history(t)` s'analyse ; les autres formes sont refusées.
    let res = check(&app("migrate drop table history(old);"));
    assert!(res.errors.iter().all(|e| e.code != "E0101"), "{:#?}", res.errors);
    for decl in [
        "migrate rename table history(notes) to history(n2);",
        "migrate drop column history(notes).title;",
    ] {
        let res = check(&app(decl));
        let e = res.errors.iter().find(|e| e.code == "E0701").expect(decl);
        assert!(e.fix.contains("its history follows"), "{e:?}");
    }
}

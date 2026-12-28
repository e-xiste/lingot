//! Retours de Notes v0.2 (28 décembre 2026) : la note « reads `notes`
//! without `is_member` » ne vise plus une vue gardée autrement que par
//! l'appel du prédicat :
//!
//! - l'appartenance écrite par une jointure (`from members m join notes n on
//!   n.notebook_id = m.notebook_id where m.user_id = session.user_id`) ;
//! - une règle qui appelle un prédicat dont le corps garde la même ligne
//!   (`policy note: can_read_note(:note_id)` et `where n.id = :note_id`).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"g\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/g.redb\"\n";

const BASE: &str = "
table notebooks (id id primary key, name text not null);
table members (id id primary key, notebook_id id not null references notebooks(id) on delete cascade, user_id id not null references auth_user(id) on delete cascade, role text not null, unique (notebook_id, user_id));
table notes (id id primary key, notebook_id id not null references notebooks(id) on delete cascade, title text not null, lang text not null);
table profiles (id id primary key, user_id id not null references auth_user(id) on delete cascade, lang text not null, unique (user_id));
table tags (id id primary key, note_id id not null references notes(id) on delete cascade, notebook_id id not null, word text not null);
predicate is_member(notebook_id id) as
  exists (select 1 from members m where m.notebook_id = :notebook_id and m.user_id = session.user_id);
predicate can_read_note(note_id id) as
  exists (select 1 from notes n join members m on m.notebook_id = n.notebook_id
          where n.id = :note_id and m.user_id = session.user_id);
view recent() as select n.id, n.title from notes n where is_member(n.notebook_id) order by n.id desc page 20 scan (notes);
policy recent: authenticated;
view titled(t text) as select n.id from notes n where n.title = :t and is_member(n.notebook_id) order by n.id limit 20;
policy titled: authenticated;
";

fn notes(extra: &str) -> Vec<(String, String)> {
    let src = SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{BASE}{extra}"))],
        ..Default::default()
    };
    let r = check(&src);
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program
        .expect("a program")
        .unguarded
        .iter()
        .map(|u| (u.view.clone(), u.table.clone()))
        .collect()
}

fn said(extra: &str) -> String {
    let src = SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{BASE}{extra}"))],
        ..Default::default()
    };
    let p = check(&src).program.expect("a program");
    lingot_check::report::unguarded_note(&p.unguarded[0])
}

fn one(view: &str) -> Vec<(String, String)> {
    vec![(view.to_string(), "notes".to_string())]
}

#[test]
fn membership_written_as_a_join_guards_the_joined_rows() {
    let join = "view mine() as select n.id, n.title from members m join notes n on n.notebook_id = m.notebook_id where m.user_id = session.user_id order by n.id limit 20;\npolicy mine: authenticated;\n";
    assert_eq!(notes(join), Vec::new());
    // Les mêmes égalités, toutes dans le `where`.
    let wh = "view mine() as select n.id from members m join notes n on n.id > 0 where m.user_id = session.user_id and m.notebook_id = n.notebook_id order by n.id limit 20;\npolicy mine: authenticated;\n";
    assert_eq!(notes(wh), Vec::new());
    // Le côté gardé joint par un `left join` : sa condition filtre ses
    // lignes (le tableau de bord de la Todo de référence).
    let counts = "view counts() as select m.notebook_id, count(n.id) as c from members m left join notes n on n.notebook_id = m.notebook_id where m.user_id = session.user_id group by m.notebook_id order by m.notebook_id limit 20;\npolicy counts: authenticated;\n";
    assert_eq!(notes(counts), Vec::new());
    // Sans la borne au compte, la jointure lit les carnets de tout le monde.
    let anyone = "view all_notes() as select n.id from members m join notes n on n.notebook_id = m.notebook_id order by n.id limit 20 scan (members);\npolicy all_notes: authenticated;\n";
    assert_eq!(notes(anyone), one("all_notes"));
    // Une autre table bornée au compte ne vaut pas appartenance : la même
    // langue que moi, ce sont les notes de tout le monde.
    let lang = "view same_lang() as select n.id from profiles me join notes n on n.lang = me.lang where me.user_id = session.user_id order by n.id limit 20;\npolicy same_lang: authenticated;\n";
    assert_eq!(notes(lang), one("same_lang"));
    // Les membres joints par un `left join` ne filtrent rien.
    let left = "view loose() as select n.id from notes n left join members m on m.notebook_id = n.notebook_id and m.user_id = session.user_id order by n.id limit 20 scan (notes);\npolicy loose: authenticated;\n";
    assert_eq!(notes(left), one("loose"));
}

#[test]
fn a_rule_whose_predicate_guards_the_same_row_guards_the_view() {
    let by_rule = "view note(note_id id) returns one as select n.id, n.title from notes n where n.id = :note_id;\npolicy note: can_read_note(:note_id) else not_found;\n";
    assert_eq!(notes(by_rule), Vec::new());
    // La note lue est liée au paramètre de proche en proche.
    let chain = "view note_tags(note_id id) as select n.title, k.word from tags k join notes n on n.id = k.note_id where k.note_id = :note_id order by k.id limit 20;\npolicy note_tags: can_read_note(:note_id) else not_found;\n";
    assert_eq!(notes(chain), Vec::new());
    // La règle porte sur une autre note que celle lue.
    let other = "view peek(note_id id, other id) returns one as select n.id, n.title from notes n where n.id = :other;\npolicy peek: can_read_note(:note_id) else not_found;\n";
    assert_eq!(notes(other), one("peek"));
}

#[test]
fn a_rule_on_a_copied_column_still_asks_for_the_guard_on_the_read_table() {
    // `tags.notebook_id` recopie le carnet de la note sans `references` :
    // rien ne prouve que la note lue est de ce carnet.
    let copied = "view tagged(notebook_id id, word text) as select n.id from tags k join notes n on n.id = k.note_id where k.notebook_id = :notebook_id and k.word = :word order by k.id limit 20;\npolicy tagged: is_member(:notebook_id) else not_found;\n";
    assert_eq!(notes(copied), one("tagged"));
    let said = said(copied);
    assert!(
        said.contains("its rule already calls `is_member` on a parameter")
            && said.contains("add `n.notebook_id = :notebook_id` to its `where`"),
        "{said}"
    );
    // Égaler aussi le carnet de la note au paramètre de la règle la garde.
    let fixed = copied.replace(
        "and k.word = :word",
        "and k.word = :word and n.notebook_id = :notebook_id",
    );
    assert_eq!(notes(&fixed), Vec::new());
}

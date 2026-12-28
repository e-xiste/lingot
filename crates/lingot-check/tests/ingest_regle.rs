//! Retours de Notes v0.2 (28 décembre 2026) : une ingestion `json_each`
//! peut joindre la ligne que la règle de l'action a prouvée
//! (`policy tag: can_edit_note(:note_id);` et `join notes n on n.id =
//! :note_id`). Avant, E0409 exigeait une colonne de compte sur `notes`, et
//! l'agent relisait la note par un `let`.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"ir\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/ir.redb\"\n";

const BASE: &str = "
table notebooks (id id primary key, name text not null, owner id not null default session.user_id references auth_user(id) on delete cascade);
table members (id id primary key, notebook_id id not null references notebooks(id) on delete cascade, user_id id not null references auth_user(id) on delete cascade, unique (notebook_id, user_id));
table notes (id id primary key, notebook_id id not null references notebooks(id) on delete cascade, title text not null);
table note_keywords (id id primary key, note_id id not null references notes(id) on delete cascade, notebook_id id not null references notebooks(id) on delete cascade, word text not null, unique (note_id, word));
predicate can_edit_note(note_id id) as
  exists (select 1 from notes n join members m on m.notebook_id = n.notebook_id
          where n.id = :note_id and m.user_id = session.user_id);
action new_notebook(name text) as
begin
  let b = insert into notebooks (name) values (:name) returning id;
  insert into members (notebook_id, user_id) values (:b, session.user_id);
end;
policy new_notebook: authenticated;
";

fn codes(extra: &str) -> Vec<String> {
    let src = SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), format!("{BASE}{extra}"))],
        ..Default::default()
    };
    check(&src)
        .errors
        .iter()
        .map(|e| format!("{} {}", e.code, e.message))
        .collect()
}

#[test]
fn a_feed_may_join_the_row_the_rule_proves() {
    let ok = "action tag(note_id id, words json) as
begin
  insert into note_keywords (note_id, notebook_id, word)
  select n.id, n.notebook_id, coalesce(json_text(e.value, ''), '') from json_each(:words, '') e join notes n on n.id = :note_id;
end;
policy tag: can_edit_note(:note_id);
";
    assert_eq!(codes(ok), Vec::<String>::new());
}

#[test]
fn a_row_the_rule_does_not_prove_is_still_refused() {
    // La règle prouve une note, le flux en joint une autre.
    let other = "action tag(note_id id, other id, words json) as
begin
  insert into note_keywords (note_id, notebook_id, word)
  select n.id, n.notebook_id, coalesce(json_text(e.value, ''), '') from json_each(:words, '') e join notes n on n.id = :other;
end;
policy tag: can_edit_note(:note_id);
";
    let c = codes(other);
    assert!(c.iter().any(|e| e.starts_with("E0409")), "{c:?}");
    // Une règle sans preuve sur ce paramètre.
    let none = "action tag(note_id id, words json) as
begin
  insert into note_keywords (note_id, notebook_id, word)
  select n.id, n.notebook_id, coalesce(json_text(e.value, ''), '') from json_each(:words, '') e join notes n on n.id = :note_id;
end;
policy tag: authenticated;
";
    let c = codes(none);
    assert!(c.iter().any(|e| e.starts_with("E0409")), "{c:?}");
    // Le flux nomme la note : la règle n'en dit rien.
    let named = "action tag(note_id id, words json) as
begin
  insert into note_keywords (note_id, notebook_id, word)
  select n.id, n.notebook_id, coalesce(json_text(e.value, ''), '') from json_each(:words, '') e join notes n on n.id = json_id(e.value, '/note');
end;
policy tag: can_edit_note(:note_id);
";
    let c = codes(named);
    assert!(c.iter().any(|e| e.starts_with("E0409")), "{c:?}");
}

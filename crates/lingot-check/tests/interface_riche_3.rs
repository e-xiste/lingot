//! Interface riche, tranche 3 (10 décembre 2026) : les sélecteurs. Un
//! `<select multiple>` remplit un paramètre `json` ; `ui="reference <vue>"`
//! cherche avec une vue de recherche et remplit un `id`. Le compilateur
//! vérifie la forme du champ, ses textes, la vue et le paramètre.

use lingot_check::{SourceSet, check};

const SOURCE: &str = "
table notes (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null,
  pinned bool not null default false
);
table links (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  note_id id not null references notes(id) on delete cascade
);
view my_notes() as
  select n.id, n.title from notes n where n.owner = session.user_id order by n.title, n.id limit 100;
policy my_notes: authenticated;
view find_notes(q text = null) as
  select n.id, n.title as label from notes n
  where n.owner = session.user_id and matches(n.title, :q)
  order by rank desc, n.id desc limit 10;
policy find_notes: authenticated;
view find_many(q text = null) as
  select n.id, n.title as label from notes n
  where n.owner = session.user_id and matches(n.title, :q)
  order by rank desc, n.id desc limit 80;
policy find_many: authenticated;
view find_two(q text = null, r text = null) as
  select n.id, n.title as label from notes n
  where n.owner = session.user_id and matches(n.title, :q)
  order by rank desc, n.id desc limit 10;
policy find_two: authenticated;
view find_named(q text = null) as
  select n.id, n.title from notes n
  where n.owner = session.user_id and matches(n.title, :q)
  order by rank desc, n.id desc limit 10;
policy find_named: authenticated;
action link_notes(notes json = null) as
begin
  delete from links where owner = session.user_id;
  insert into links (owner, note_id)
    select session.user_id, x.id from json_each(:notes, '') e
    join notes x on x.id = json_id(e.value, '') where x.owner = session.user_id;
end;
policy link_notes: authenticated;
action tag_notes(notes text = null) as
begin
  update notes set pinned = true where owner = session.user_id and title = :notes;
end;
policy tag_notes: authenticated;
action pin_note(id id) as
begin
  -- Rapport n° 58 (G1), changement de règle délibéré : l'action relit la
  -- vue de la référence pour l'`id` reçu (E0524).
  check exists (select 1 from notes n where n.id = :id and n.owner = session.user_id) else 'not_found';
  update notes set pinned = true where id = :id and owner = session.user_id;
end;
policy pin_note: authenticated;
action name_note(id text) as
begin
  update notes set pinned = true where title = :id and owner = session.user_id;
end;
policy name_note: authenticated;
page \"/\" () load notes = my_notes() render \"p.html\" layout \"base.html\";
";

const MULTI: &str = "data-multiselect-labels=\"Remove|No match|1 match|# matches\"";
const REF: &str = "data-reference-labels=\"No match|1 match|# matches|Search failed\"";

fn app(page: &str) -> SourceSet {
    SourceSet {
        toml: Some("name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n[ui]\n".into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            (
                "base.html".into(),
                "<!doctype html><html lang=\"en\"><head><title>T</title></head><body>{{> content}}</body></html>"
                    .into(),
            ),
            ("p.html".into(), format!("<h1>Notes</h1>{page}")),
        ],
        ..Default::default()
    }
}

fn codes(page: &str) -> Vec<(String, String)> {
    let res = check(&app(page));
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "{e:?}");
    }
    res.errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone()))
        .collect()
}

fn multi(action: &str, attrs: &str) -> String {
    format!(
        "<form lingot-action=\"{action}\"><label ui=\"label\">Notes <select {attrs} name=\"notes\">\
{{{{#each notes.rows as n}}}}<option value=\"{{{{n.id}}}}\">{{{{n.title}}}}</option>{{{{/each}}}}</select></label>\
<button ui=\"button\">Link</button></form>"
    )
}

fn reference(action: &str, view: &str, attrs: &str) -> String {
    format!(
        "<form lingot-action=\"{action}\"><label ui=\"label\">Note <select ui=\"reference {view}\" name=\"id\" {attrs}>\
<option value=\"\">Search a note</option></select></label><button ui=\"button\">Pin</button></form>"
    )
}

#[test]
fn a_multiple_choice_fills_a_json_parameter() {
    let ok = multi("link_notes", &format!("multiple ui=\"multiselect\" {MULTI}"));
    let res = check(&app(&ok));
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let p = res.program.unwrap();
    let a = p.actions.iter().position(|a| a.name == "link_notes").unwrap();
    assert_eq!(p.multi_params, vec![(a, 0)]);
    assert!(p.references.is_empty());
    let sheet = p.stylesheet.as_ref().unwrap();
    assert!(sheet.scripts.iter().any(|s| s.name == "picker"));
    let css = String::from_utf8(sheet.css.clone()).unwrap();
    assert!(css.contains(".ui-picker-chip"), "picker rules kept");
    // Un `<select multiple>` natif aussi : la règle vient du formulaire.
    assert_eq!(codes(&multi("link_notes", "multiple ui=\"select\"")), vec![]);
    // Un paramètre qui n'est pas `json`.
    let e = codes(&multi("tag_notes", &format!("multiple ui=\"multiselect\" {MULTI}")));
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!(e[0].0, "E0507");
    assert!(e[0].1.contains("is not `json`"), "{e:?}");
}

#[test]
fn a_multiple_choice_has_its_shape_and_its_texts() {
    let e = codes(&multi("link_notes", &format!("ui=\"multiselect\" {MULTI}")));
    assert_eq!(e[0].0, "E0517", "{e:?}");
    assert!(e[0].1.contains("without `multiple`"));
    let e = codes(&multi(
        "link_notes",
        &format!("multiple size=\"4\" ui=\"multiselect\" {MULTI}"),
    ));
    assert_eq!(e[0].0, "E0517", "{e:?}");
    let e = codes(&multi("link_notes", "multiple ui=\"multiselect\""));
    assert_eq!(e[0].0, "E0518", "{e:?}");
    let e = codes(&multi(
        "link_notes",
        "multiple ui=\"multiselect\" data-multiselect-labels=\"Remove|No match|1 match\"",
    ));
    assert_eq!(e[0].0, "E0518", "{e:?}");
    let e = codes(&multi(
        "link_notes",
        "multiple ui=\"multiselect\" data-multiselect-labels=\"Remove|No match|1 match|Some matches\"",
    ));
    assert_eq!(e[0].0, "E0518", "{e:?}");
    // Les textes d'un autre composant.
    let e = codes(&multi("link_notes", &format!("multiple ui=\"select\" {MULTI}")));
    assert_eq!(e[0].0, "E0517", "{e:?}");
    // Dans une zone `lingot-live`.
    let live = format!(
        "<div lingot-live>{}</div>",
        multi("link_notes", &format!("multiple ui=\"multiselect\" {MULTI}"))
    );
    assert!(codes(&live).iter().any(|e| e.0 == "E0517"), "{:?}", codes(&live));
    // Les noms d'ailleurs mènent au composant.
    let e = codes(&multi("link_notes", &format!("multiple ui=\"select tags\" {MULTI}")));
    assert_eq!(e[0].0, "E0517", "{e:?}");
}

#[test]
fn a_reference_searches_with_a_search_view() {
    let ok = reference("pin_note", "find_notes", REF);
    let res = check(&app(&ok));
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let p = res.program.unwrap();
    let v = p.views.iter().position(|v| v.name == "find_notes").unwrap();
    assert_eq!(p.references, vec![v]);
    for (view, why) in [
        ("my_notes", "one parameter"),
        ("find_two", "one parameter"),
        ("find_named", "`label`"),
        ("find_many", "`limit n`"),
        ("find_nots", "names no view"),
    ] {
        let e = codes(&reference("pin_note", view, REF));
        assert_eq!(e.len(), 1, "{view}: {e:?}");
        assert_eq!(e[0].0, "E0524", "{view}: {e:?}");
        assert!(e[0].1.contains(why), "{view}: {e:?}");
    }
    // Le paramètre reçoit un `id`.
    let e = codes(&reference("name_note", "find_notes", REF));
    assert_eq!(e[0].0, "E0524", "{e:?}");
    assert!(e[0].1.contains("is not `id`"));
}

#[test]
fn a_reference_has_its_shape_and_its_texts() {
    let e = codes(&reference("pin_note", "find_notes", ""));
    assert_eq!(e[0].0, "E0518", "{e:?}");
    let e = codes(&reference("pin_note", "find_notes", &format!("multiple {REF}")));
    assert_eq!(e[0].0, "E0517", "{e:?}");
    let e = codes(&reference(
        "pin_note",
        "find_notes",
        &format!("data-reference=\"x\" {REF}"),
    ));
    assert_eq!(e[0].0, "E0517", "{e:?}");
    // La vue est le mot qui suit `reference`.
    let e = codes(&reference("pin_note", "", REF).replace("reference \"", "reference\""));
    assert_eq!(e[0].0, "E0517", "{e:?}");
}

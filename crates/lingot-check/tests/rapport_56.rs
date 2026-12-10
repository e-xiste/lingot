//! Rapport n° 56 (10 décembre 2026), M3 : un `ui="form"` sans `autosave`
//! dont l'action vérifie une version (`check ... status 409`) est protégé au
//! retour arrière comme une sauvegarde automatique. `data-form-kept` et
//! `data-form-conflict` y sont exigés (E0518) ; sans version vérifiée, ils
//! sont refusés (E0517). La règle s'attache à l'action, pas à `autosave`.

use lingot_check::{SourceSet, check};

const TOML: &str =
    "name = \"c\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/c.redb\"\n[ui]\ntheme = \"aura\"\n";

const SCHEMA: &str = "
table notes (id id primary key, body text not null, version int not null default 0);
view note(id id) returns one as select n.id, n.body, n.version from notes n where n.id = :id;
policy note: public;
action rename(id id, body text) as begin
  update notes set body = :body where id = :id; end;
policy rename: public unscoped (notes);
action save(id id, version int, body text) as begin
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set body = :body, version = :version + 1 where id = :id; end;
policy save: public unscoped (notes);
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/x/{id}\" (id id) load note = note(id => :id) render \"x.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>T</title></head><body>{{> content}}</body></html>\n";

const TEXTS: &str = " data-form-offline=\"Offline\" data-form-failed=\"Failed\" data-form-expired=\"Expired\"";
const KEPT: &str = " data-form-kept=\"Your text, not saved:\"";
const CONFLICT: &str = " data-form-conflict=\"Changed elsewhere.\"";

fn page(act: &str, extra: &str) -> SourceSet {
    let hidden = if act == "save" {
        "<input type=\"hidden\" name=\"version\" value=\"{{note.version}}\">"
    } else {
        ""
    };
    let form = format!(
        "<h1>X</h1><form ui=\"form\" lingot-action=\"{act}\"{TEXTS}{extra}><input type=\"hidden\" name=\"id\" value=\"{{{{note.id}}}}\">{hidden}<label ui=\"label\">Body <textarea ui=\"textarea\" name=\"body\"></textarea></label><button ui=\"button\">Save</button></form>\n"
    );
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SCHEMA.into())],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("login.html".into(), "<h1>L</h1>\n".into()),
            ("x.html".into(), form),
        ],
        ..Default::default()
    }
}

fn errors(src: &SourceSet) -> Vec<(&'static str, String, String)> {
    check(src)
        .errors
        .into_iter()
        .map(|e| (e.code, e.message, e.fix))
        .collect()
}

#[test]
fn a_versioned_form_needs_the_texts_of_a_conflict() {
    for (extra, missing) in [
        ("", "data-form-kept"),
        (KEPT, "data-form-conflict"),
        (CONFLICT, "data-form-kept"),
    ] {
        let errs = errors(&page("save", extra));
        assert!(
            errs.iter().any(|(c, m, f)| *c == "E0518"
                && m.contains(&format!(
                    "without `{missing}` calls action `save`, which checks a version"
                ))
                && f.contains(&format!("`{missing}=\""))),
            "{extra:?}: {errs:?}"
        );
    }
    let both = format!("{KEPT}{CONFLICT}");
    assert_eq!(errors(&page("save", &both)), vec![]);
}

#[test]
fn the_texts_of_a_conflict_need_an_action_that_checks_a_version() {
    assert_eq!(errors(&page("rename", "")), vec![]);
    for (extra, attr) in [(KEPT, "data-form-kept"), (CONFLICT, "data-form-conflict")] {
        let errs = errors(&page("rename", extra));
        assert!(
            errs.iter().any(|(c, m, f)| *c == "E0517"
                && m.contains(&format!("`{attr}` on a form whose action `rename` checks no version"))
                && f.contains("status 409")),
            "{extra:?}: {errs:?}"
        );
    }
}

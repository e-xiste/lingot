//! Interface riche, tranche 2 (10 décembre 2026) : ce que le compilateur
//! vérifie avec le schéma. `{{markdown x}}` lit un `text` ; la cellule d'un
//! tableau éditable appelle une action dont les paramètres sont ses champs,
//! sous la règle d'accès de l'action ; le module et sa feuille ne viennent
//! que sur la page qui s'en sert.

use lingot_check::{SourceSet, check};

const SOURCE: &str = "
table notes (id id primary key, title text not null, words int not null default 0, body text not null default '', version int not null default 0);
view all_notes() as select n.id, n.title, n.words, n.body, n.version from notes n order by n.id limit 50 scan (notes);
policy all_notes: public;
action rename_note(id id, version int, title text) as
begin
  check length(:title) between 2 and 40 else 'title_length';
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set title = :title, version = :version + 1 where id = :id;
end;
policy rename_note: public unscoped (notes);
page \"/\" () load notes = all_notes() render \"p.html\" layout \"base.html\";
page \"/other\" () render \"o.html\" layout \"base.html\";
";

const TEXTS: &str = "data-form-offline=\"Offline.\" data-form-failed=\"Failed.\" data-form-expired=\"Expired.\" data-form-kept=\"Yours:\" data-form-conflict=\"Changed elsewhere.\"";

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
            ("o.html".into(), "<h1>Other</h1>".into()),
        ],
        ..Default::default()
    }
}

fn codes(page: &str) -> Vec<(String, String)> {
    check(&app(page))
        .errors
        .iter()
        .map(|e| (e.code.to_string(), e.message.clone()))
        .collect()
}

// Rapport n° 57, m9 (10 décembre 2026) : une grille éditable a un nom.
fn grid(fields: &str) -> String {
    format!(
        "<table ui=\"datatable editable\" aria-label=\"Notes\"><thead><tr><th id=\"h\">Title</th></tr></thead><tbody>{{{{#each notes.rows as n}}}}<tr>\
<td><form ui=\"form\" lingot-action=\"rename_note\" {TEXTS}><input type=\"hidden\" name=\"id\" value=\"{{{{n.id}}}}\">{fields}\
<button ui=\"button\">Save</button></form></td></tr>{{{{/each}}}}</tbody></table>"
    )
}

#[test]
fn markdown_reads_a_text() {
    assert_eq!(
        codes("{{#each notes.rows as n}}<article>{{markdown n.body}}</article>{{/each}}"),
        vec![]
    );
    let e = codes("{{#each notes.rows as n}}<article>{{markdown n.words}}</article>{{/each}}");
    assert_eq!(
        e,
        vec![(
            "E0505".to_string(),
            "`{{markdown n.words}}` reads a value that is not `text`".to_string()
        )]
    );
}

#[test]
fn an_editable_cell_calls_its_action_with_its_parameters() {
    let ok = grid(
        "<input type=\"hidden\" name=\"version\" value=\"{{n.version}}\"><input ui=\"input\" name=\"title\" value=\"{{n.title}}\" aria-labelledby=\"h\">",
    );
    let res = check(&app(&ok));
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    // Le module et la feuille de la grille, sur cette page seulement.
    let p = res.program.unwrap();
    let sheet = p.stylesheet.as_ref().unwrap();
    assert!(sheet.scripts.iter().any(|s| s.name == "datatable"));
    let css = String::from_utf8(sheet.css.clone()).unwrap();
    assert!(css.contains(".ui-datatable-editable"), "editable rules kept");
    assert!(!css.contains(".ui-markdown-toolbar"), "markdown rules pruned");
    // Un champ qui n'est pas un paramètre de l'action.
    let e = codes(&grid(
        "<input type=\"hidden\" name=\"version\" value=\"{{n.version}}\"><input ui=\"input\" name=\"words\" value=\"{{n.words}}\" aria-labelledby=\"h\">",
    ));
    assert!(e.iter().any(|(c, _)| c == "E0503"), "{e:?}");
    // Un paramètre requis qui manque (la version).
    let e = codes(&grid(
        "<input ui=\"input\" name=\"title\" value=\"{{n.title}}\" aria-labelledby=\"h\">",
    ));
    assert!(e.iter().any(|(c, _)| c == "E0504"), "{e:?}");
}

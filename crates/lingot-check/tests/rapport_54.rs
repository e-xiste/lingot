//! Rapport n° 54 (9 décembre 2026), vérifications du composant `ui="form"` :
//! - m2 : un `ui="form"` apporté par une inclusion dans une zone
//!   `lingot-live` est refusé (E0517), à toute profondeur ;
//! - m3 : les versions par langue d'un gabarit ont les mêmes composants et
//!   options (E0506) ;
//! - m9 : `autosave` exige un `check ... status 409` qui compare une colonne
//!   que l'action écrit ensuite à un de ses paramètres (E0517) ;
//! - textes du module : `data-form-failed`, `-expired` requis, `-kept` avec
//!   `autosave`, lus par E0516 dans une application à plusieurs langues.
//!
//! Les cas reprennent ceux du testeur (`essais/testeur-54/cas`).

use lingot_check::{SourceSet, check};

const MONO: &str =
    "name = \"c\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/c.redb\"\n[ui]\ntheme = \"aura\"\n";
const I18N: &str = "name = \"c\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/c.redb\"\n[ui]\ntheme = \"aura\"\n[i18n]\nlanguages = \"fr en\"\n";

const SCHEMA: &str = "
table notes (id id primary key, body text not null, version int not null default 0);
view note(id id) returns one as select n.id, n.body, n.version from notes n where n.id = :id;
policy note: public;
action add(body text) as begin check length(:body) between 2 and 20 else 'len'; insert into notes (body) values (:body); end;
policy add: public;
action save(id id, version int, body text) as begin
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set body = :body, version = :version + 1 where id = :id; end;
policy save: public unscoped (notes);
action save_fake(id id, version int, body text) as begin
  check 1 = 1 else 'never' status 409;
  update notes set body = :body where id = :id; end;
policy save_fake: public unscoped (notes);
action save_bound(id id, version int, body text) as begin
  check :version >= 0 else 'stale' status 409;
  update notes set body = :body where id = :id; end;
policy save_bound: public unscoped (notes);
action save_unwritten(id id, version int, body text) as begin
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;
  update notes set body = :body where id = :id; end;
policy save_unwritten: public unscoped (notes);
action save_id_only(id id, version int, body text) as begin
  check exists (select 1 from notes n where n.id = :id) else 'gone' status 409;
  update notes set body = :body, version = :version + 1 where id = :id; end;
policy save_id_only: public unscoped (notes);
action save_let(id id, version int, body text) as begin
  let v = select n.version from notes n where n.id = :id;
  check :v = :version else 'stale' status 409;
  update notes set body = :body, version = :version + 1 where id = :id; end;
policy save_let: public unscoped (notes);
action save_after(id id, version int, body text) as begin
  update notes set body = :body, version = :version + 1 where id = :id;
  check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409; end;
policy save_after: public unscoped (notes);
action save_or(id id, version int, body text) as begin
  check exists (select 1 from notes n where n.id = :id and (n.version = :version or :version = 0)) else 'stale' status 409;
  update notes set body = :body, version = :version + 1 where id = :id; end;
policy save_or: public unscoped (notes);
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/x/{id}\" (id id) load note = note(id => :id) render \"x.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>T</title></head><body>{{> content}}</body></html>\n";
const BASE_I18N: &str = "<!doctype html>\n<html lang=\"{{request.lang}}\"><head><meta charset=\"utf-8\"><title>{{t 'k'}}</title></head><body>{{> content}}</body></html>\n";

const TEXTS: &str = " data-form-offline=\"Offline\" data-form-failed=\"Failed\" data-form-expired=\"Expired\"";
const AUTO: &str =
    " data-form-saving=\"Saving\" data-form-saved=\"Saved\" data-form-conflict=\"Conflict\" data-form-kept=\"Kept\"";
const HIDDEN: &str = "<input type=\"hidden\" name=\"id\" value=\"{{note.id}}\"><input type=\"hidden\" name=\"version\" value=\"{{note.version}}\">";

/// Les textes du retour arrière, exigés sans `autosave` quand l'action
/// vérifie une version.
const BACK: &str = " data-form-conflict=\"Conflict\" data-form-kept=\"Kept\"";

/// Le formulaire du testeur : `ui`, action, textes.
///
/// Changement délibéré du 10 décembre 2026 (rapport n° 56, M3) : un
/// `ui="form"` sans `autosave` vers `save`, qui vérifie une version, porte
/// `data-form-conflict` et `data-form-kept`, désormais exigés (E0518).
fn form(ui: &str, act: &str) -> String {
    let auto = if ui.contains("autosave") {
        AUTO
    } else if act == "save" {
        BACK
    } else {
        ""
    };
    let hidden = if act.starts_with("save") { HIDDEN } else { "" };
    format!(
        "<form ui=\"{ui}\" lingot-action=\"{act}\"{TEXTS}{auto}>{hidden}<textarea name=\"body\"></textarea><button>Go</button></form>\n"
    )
}

fn app(toml: &str, templates: &[(&str, &str)], messages: Option<&str>) -> SourceSet {
    let i18n = toml == I18N;
    let mut all: Vec<(String, String)> = vec![
        ("base.html".into(), if i18n { BASE_I18N } else { BASE }.into()),
        (
            "login.html".into(),
            if i18n { "<h1>{{t 'k'}}</h1>\n" } else { "<h1>L</h1>\n" }.into(),
        ),
    ];
    all.extend(templates.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), SCHEMA.into())],
        templates: all,
        messages: messages
            .map(|m| vec![("en.toml".into(), m.into()), ("fr.toml".into(), m.into())])
            .unwrap_or_default(),
        ..Default::default()
    }
}

fn mono(x: &str, extra: &[(&str, &str)]) -> SourceSet {
    let page = format!("<h1>X</h1>{x}");
    let mut t = vec![("x.html", page.as_str())];
    t.extend_from_slice(extra);
    app(MONO, &t, None)
}

fn errors(src: &SourceSet) -> Vec<(&'static str, String, String)> {
    check(src)
        .errors
        .into_iter()
        .map(|e| (e.code, e.message, e.fix))
        .collect()
}

fn refused(src: &SourceSet, code: &str, want: &str) -> String {
    let errs = errors(src);
    let e = errs
        .iter()
        .find(|(c, m, f)| *c == code && m.contains(want) && !f.is_empty())
        .unwrap_or_else(|| panic!("{want}: {errs:?}"));
    e.2.clone()
}

fn ok(src: &SourceSet) {
    let errs = errors(src);
    assert!(errs.is_empty(), "{errs:?}");
}

#[test]
fn the_cases_of_the_tester_pass_as_before() {
    // c00, c04 : un formulaire, un par ligne.
    ok(&mono(&form("form", "add"), &[]));
    // c27 : dans un dialogue.
    ok(&mono(
        &format!(
            "<dialog ui=\"dialog\" id=\"d\" aria-label=\"D\">{}</dialog><button commandfor=\"d\" command=\"show-modal\">o</button>",
            form("form", "add")
        ),
        &[],
    ));
    // c22 : une zone dans le formulaire.
    ok(&mono(
        &form("form", "add").replace(
            "<button>",
            "<ul lingot-live>{{#if note.id}}<li>{{note.body}}</li>{{/if}}</ul><button>",
        ),
        &[],
    ));
    // c12, c18, c19 : blancs, tabulation.
    for ui in ["form  autosave", "form\tautosave", " form autosave"] {
        ok(&mono(&form(ui, "save"), &[]));
    }
}

/// m2 : par une inclusion, sous un `{{#if}}`, à deux niveaux.
#[test]
fn m2_a_form_included_in_a_live_zone_is_refused() {
    let part = form("form", "add");
    let fix = refused(
        &mono("<div lingot-live>{{> part}}</div>", &[("_part.html", &part)]),
        "E0517",
        "`_part.html` holds a `ui=\"form\"` and is included inside a `lingot-live` zone",
    );
    assert!(fix.contains("include the form outside the zone"), "{fix}");
    let wrapped = format!("<div>{part}</div>");
    refused(
        &mono(
            "<div lingot-live>{{#if note.id}}{{> part}}{{/if}}</div>",
            &[("_part.html", &wrapped)],
        ),
        "E0517",
        "`_part.html` holds a `ui=\"form\"`",
    );
    refused(
        &mono(
            "<div lingot-live>{{> outer}}</div>",
            &[("_outer.html", "<section>{{> part}}</section>"), ("_part.html", &part)],
        ),
        "E0517",
        "`_part.html` holds a `ui=\"form\"`",
    );
    // La page entière dans une zone de la mise en page.
    let mut src = mono(&part, &[]);
    src.templates[0].1 = BASE.replace("{{> content}}", "<main lingot-live>{{> content}}</main>");
    refused(&src, "E0517", "`x.html` holds a `ui=\"form\"`");
    // Hors zone : admis ; un formulaire sans composant dans la zone aussi.
    ok(&mono("<div>{{> part}}</div>", &[("_part.html", &part)]));
    let plain = "<form lingot-action=\"add\"><textarea name=\"body\"></textarea><button>Go</button></form>";
    ok(&mono("<div lingot-live>{{> part}}</div>", &[("_part.html", plain)]));
}

const MSGS: &str = "k = \"K\"\noff = \"Hors ligne\"\n";

/// `BACK`, traduit.
const BACK_T: &str = " data-form-conflict=\"{{t 'off'}}\" data-form-kept=\"{{t 'off'}}\"";

fn translated(f: &str) -> String {
    let mut f = f.to_string();
    for t in ["Offline", "Failed", "Expired", "Saving", "Saved", "Conflict", "Kept"] {
        f = f.replace(&format!("\"{t}\""), "\"{{t 'off'}}\"");
    }
    f.replace("<button>Go</button>", "<button>{{t 'k'}}</button>")
}

fn versions(fr: &str, en: &str) -> SourceSet {
    let fr = format!("<h1>{{{{t 'k'}}}}</h1>{fr}");
    let en = format!("<h1>{{{{t 'k'}}}}</h1>{en}");
    app(I18N, &[("x.fr.html", &fr), ("x.en.html", &en)], Some(MSGS))
}

/// m3 : `m03b`, `m04b`, `m04c` refusés ; mêmes composants, admis.
#[test]
fn m3_the_versions_of_a_template_have_the_same_components() {
    let auto = translated(&form("form autosave", "save"));
    let plain = translated(&form("form", "save"));
    ok(&versions(&auto, &auto));
    ok(&versions(&plain, &plain));
    // Aux blancs près.
    ok(&versions(&auto, &auto.replace("form autosave", "form \t autosave")));
    // m03b, m04c : `autosave` d'un seul côté.
    let fix = refused(
        &versions(&auto, &plain),
        "E0506",
        "attribute `<form ui=\"form autosave\">`",
    );
    assert!(fix.contains("components"), "{fix}");
    // m04b : le composant d'un seul côté.
    let none = plain.replace(" ui=\"form\"", "");
    let none = none
        .replace(" data-form-offline=\"{{t 'off'}}\"", "")
        .replace(" data-form-failed=\"{{t 'off'}}\"", "")
        .replace(" data-form-expired=\"{{t 'off'}}\"", "")
        // Rapport n° 56 : les textes du retour arrière partent avec le composant.
        .replace(BACK_T, "");
    refused(&versions(&plain, &none), "E0506", "attribute `<form ui=\"form\">`");
    // Toute option d'un composant.
    refused(
        &versions(
            "<p ui=\"message success\">{{t 'k'}}</p>",
            "<p ui=\"message warn\">{{t 'k'}}</p>",
        ),
        "E0506",
        "ui=\"message",
    );
}

/// m9 : le `status 409` doit comparer une colonne que l'`update` écrit.
#[test]
fn m9_an_autosave_checks_a_version_that_the_action_writes() {
    ok(&mono(&form("form autosave", "save"), &[]));
    ok(&mono(&form("form autosave", "save_let"), &[]));
    for act in [
        "save_fake",
        "save_bound",
        "save_unwritten",
        "save_id_only",
        "save_after",
        "save_or",
    ] {
        let fix = refused(
            &mono(&form("form autosave", act), &[]),
            "E0517",
            &format!(
                "calls action `{act}`, whose conflict code (`status 409`) checks no version of the row it updates"
            ),
        );
        assert!(
            fix.contains("`check exists (select 1 from notes n where n.id = :id and n.version = :version) else 'stale' status 409;`"),
            "{fix}"
        );
        // Sans `autosave`, rien n'est exigé.
        ok(&mono(&form("form", act), &[]));
    }
    // Sans code 409 du tout : le message d'avant.
    refused(
        &mono(&form("form autosave", "add"), &[]),
        "E0517",
        "calls action `add`, which has no conflict code",
    );
}

/// Un gabarit commun aux langues (une version par langue écrit son texte
/// en dur, dans sa langue).
fn shared(x: &str) -> SourceSet {
    let page = format!("<h1>{{{{t 'k'}}}}</h1>{x}");
    app(I18N, &[("x.html", &page)], Some(MSGS))
}

/// Les textes du module, dans une application à plusieurs langues : lus
/// par E0516, `{{t}}` admis.
#[test]
fn the_texts_of_the_module_are_translated() {
    let f = translated(&form("form autosave", "save"));
    ok(&shared(&f));
    let gone = f.replace(
        "data-form-kept",
        "data-form-gone=\"{{t 'off'}}\" data-form-too-large=\"{{t 'off'}}\" data-form-kept",
    );
    ok(&shared(&gone));
    for attr in ["data-form-failed", "data-form-expired", "data-form-kept"] {
        let hard = f.replacen(
            &format!("{attr}=\"{{{{t 'off'}}}}\""),
            &format!("{attr}=\"Written here\""),
            1,
        );
        assert_ne!(hard, f, "{attr}");
        refused(&shared(&hard), "E0516", "Written here");
    }
    let hard = gone.replacen("data-form-gone=\"{{t 'off'}}\"", "data-form-gone=\"Written here\"", 1);
    refused(&shared(&hard), "E0516", "Written here");
}

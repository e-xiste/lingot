//! Rapport n° 50 (9 décembre 2026) : un gabarit refusé faisait déclarer
//! « used by no template » (E0228) toutes ses clés de catalogue, et ces
//! erreurs fausses passaient avant la vraie sous la limite de
//! `lingot_check` (A1). Le chemin `request.theme` manquait à la liste de
//! E0505 (A10).

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"posts\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[i18n]\nlanguages = \"fr en\"\n";

const SOURCE: &str = "
table posts (
  id id primary key,
  title text not null
);
view all_posts() as
  select p.id, p.title from posts p order by p.id limit 50 scan (posts);
policy all_posts: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load posts = all_posts() render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a href=\"/_lingot/lang/fr?then={{request.target}}\">{{t 'lang.fr'}}</a><a href=\"/_lingot/lang/en?then={{request.target}}\">{{t 'lang.en'}}</a>{{> content}}</body></html>";
const LOGIN: &str = "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>";
const HOME: &str = "{{#each posts.rows as p}}<p>{{p.title}}</p>{{else}}<p>{{t 'home.empty'}}</p>{{/each}}";

fn catalog(lang: &str, extra: &str) -> String {
    let (name, go, empty) = if lang == "fr" {
        ("Billets", "Entrer", "Aucun billet.")
    } else {
        ("Posts", "Sign in", "No posts.")
    };
    format!(
        "app.name = \"{name}\"\nlang.fr = \"Français\"\nlang.en = \"English\"\nlogin.go = \"{go}\"\nhome.empty = \"{empty}\"\n{extra}"
    )
}

fn run(base: &str, home: &str, extra: &str) -> Vec<(String, &'static str, String)> {
    let src = SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), base.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        messages: vec![
            ("en.toml".into(), catalog("en", extra)),
            ("fr.toml".into(), catalog("fr", extra)),
        ],
        ..Default::default()
    };
    check(&src)
        .errors
        .into_iter()
        .map(|e| (e.file, e.code, e.message))
        .collect()
}

#[test]
fn the_application_compiles() {
    assert_eq!(run(BASE, HOME, ""), Vec::new());
}

/// Le gabarit commun est refusé avant ses `{{t}}` : ses clés ne sont pas
/// déclarées inutilisées, seule la vraie erreur est rendue.
#[test]
fn a1_a_refused_template_does_not_make_its_keys_unused() {
    // Rapport n° 51, changement de règle délibéré : `<meta name="description">`
    // admet désormais `{{t}}` ; une autre `<meta>` reste refusée.
    let base = BASE.replace("<head>", "<head><meta name=\"keywords\" content=\"{{t 'app.name'}}\">");
    let errs = run(&base, HOME, "");
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].1, "E0501", "{errs:?}");
    assert_eq!(errs[0].0, "templates/base.html");
}

/// Tout compile : une clé que nul gabarit n'emploie reste refusée.
#[test]
fn a1_an_unused_key_is_still_refused_when_every_template_compiles() {
    let errs = run(BASE, HOME, "home.old = \"x\"\n");
    assert!(
        errs.iter()
            .any(|e| e.1 == "E0228" && e.2 == "message `home.old` is used by no template"),
        "{errs:?}"
    );
}

/// Une clé inutilisée se déduit des gabarits : elle passe après une erreur
/// de gabarit qui ne les empêche pas d'être lus (chemin inconnu, E0505).
#[test]
fn a1_derived_errors_come_after_template_errors() {
    let home = format!("{HOME}<p>{{{{params.nope.deep}}}}</p>");
    let errs = run(BASE, &home, "home.old = \"x\"\n");
    let codes: Vec<&str> = errs.iter().map(|e| e.1).collect();
    let unused = errs
        .iter()
        .position(|e| e.2.ends_with("is used by no template"))
        .expect("the unused key");
    let template = errs
        .iter()
        .position(|e| e.0.starts_with("templates/"))
        .expect("the template error");
    assert!(template < unused, "{codes:?}");
}

/// A10 : la correction d'un chemin inconnu cite `request.theme`.
#[test]
fn a10_an_unknown_path_lists_request_theme() {
    let src = SourceSet {
        toml: Some("name = \"posts\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n[ui]\n".into()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            (
                "base.html".into(),
                "<!doctype html><html lang=\"en\"><head><title>P</title></head><body><h1>P</h1>{{> content}}</body></html>".into(),
            ),
            ("home.html".into(), "<p>{{request.nope}}</p>".into()),
            (
                "login.html".into(),
                "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>Go</button></form>".into(),
            ),
        ],
        ..Default::default()
    };
    let errs = check(&src).errors;
    let e = errs.iter().find(|e| e.code == "E0505").expect("E0505");
    for path in ["request.target", "request.lang", "request.theme"] {
        assert!(e.fix.contains(path), "{}", e.fix);
    }
}

//! Rapport n° 52 (9 décembre 2026), à la vérification :
//! - Mo1 : un attribut répété sur un même élément est refusé, partout ;
//! - m1 : `{{#head}}` hors de `<head>` dans une mise en page, dans un
//!   élément d'une page, ou qui contient du texte ;
//! - m2 : `canonical` et `hreflang` écrits à la main quand Lingot les écrit.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n";

const PATH_TOML: &str = "name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n[i18n]\nlanguages = \"fr de\"\npath = true\n[seo]\norigin = \"https://site.example\"\n";

const SOURCE: &str = "table posts (id id primary key, summary text not null);
view post(id id) returns one as select p.id, p.summary from posts p where p.id = :id;
policy post: public;
page \"/\" (id id = 1) load post = post(id => :id) render \"p.html\" layout \"base.html\";
";

const LAYOUT: &str = "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\">{{#head}}<title>Site</title>{{/head}}</head><body>{{> content}}</body></html>";

fn app(toml: &str, layout: &str, page: &str) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![("base.html".into(), layout.into()), ("p.html".into(), page.into())],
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

fn refused(src: &SourceSet, code: &str, want: &str) {
    let errs = errors(src);
    assert!(
        errs.iter()
            .any(|(c, m, f)| *c == code && m.contains(want) && !f.is_empty()),
        "{want}: {errs:?}"
    );
}

/// Mo1 : les cas du testeur (`h7c`, `d6`, `d7`) et d'autres attributs.
#[test]
fn mo1_a_repeated_attribute_is_refused_on_every_element() {
    for page in [
        "{{#head}}<meta name=\"referrer\" name=\"description\" content=\"{{post.summary}}\">{{/head}}<h1>P</h1>",
        "<meta name=\"robots\" name=\"description\" content=\"{{post.summary}}\"><h1>P</h1>",
        "<meta name=\"viewport\" name=\"description\" content=\"{{post.summary}}\"><h1>P</h1>",
        "<meta name=\"description\" name=\"referrer\" content=\"{{post.summary}}\"><h1>P</h1>",
        "<h1>P</h1><a href=\"/x\" target=\"_blank\" target=\"_self\">a</a>",
        "<h1>P</h1><a href=\"https://evil.test/\" href=\"/x\">a</a>",
        "<h1 title=\"a\" TITLE=\"b\">P</h1>",
        "<h1>P</h1><p class=\"a\" class=\"b\">x</p>",
    ] {
        let src = app(TOML, LAYOUT, page);
        refused(&src, "E0501", "is written twice");
    }
    // Un seul de chaque : admis.
    let src = app(
        TOML,
        LAYOUT,
        "{{#head}}<meta name=\"description\" content=\"{{post.summary}}\">{{/head}}<h1 title=\"a\" class=\"b\">P</h1>",
    );
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
}

/// m1 : un bloc dans un élément de la page, hors du `<head>` de la mise en
/// page, ou qui contient du texte.
#[test]
fn m1_a_head_block_sits_in_head_and_holds_no_text() {
    // Dans un élément de la page (`h13_in_div`).
    let src = app(TOML, LAYOUT, "<div>{{#head}}<title>X</title>{{/head}}</div><h1>P</h1>");
    refused(&src, "E0506", "`{{#head}}` inside `<div>`");
    // Dans le corps de la mise en page (`h29_layout_block_in_body`).
    let layout = "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"></head><body><div>{{#head}}<title>Site</title>{{/head}}</div>{{> content}}</body></html>";
    refused(&app(TOML, layout, "<h1>P</h1>"), "E0506", "`{{#head}}` inside `<div>`");
    // Hors de tout élément dans une mise en page.
    let layout = "{{#head}}<title>Site</title>{{/head}}<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"></head><body>{{> content}}</body></html>";
    refused(&app(TOML, layout, "<h1>P</h1>"), "E0506", "is outside `<head>`");
    // Du texte, même de la ponctuation (`h24_head_text`), ou une valeur.
    for page in [
        "{{#head}}<title>X</title>++<meta name=\"description\" content=\"d\">{{/head}}<h1>P</h1>",
        "{{#head}}&nbsp;<title>X</title>{{/head}}<h1>P</h1>",
        "{{#head}}<title>X</title>{{post.summary}}{{/head}}<h1>P</h1>",
    ] {
        refused(&app(TOML, LAYOUT, page), "E0506", "text in `{{#head}}`");
    }
    // Des blancs, des commentaires et le texte du `<title>` : admis.
    let src = app(
        TOML,
        LAYOUT,
        "{{#head}}\n  <title>X {{post.summary}}</title>\n  <!-- d -->\n  <meta name=\"description\" content=\"{{post.summary}}\">\n{{/head}}\n<h1>P</h1>",
    );
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
}

/// m2 : avec la langue dans le chemin, Lingot écrit `canonical` et
/// `hreflang` ; à la main, ils sont refusés. Sans elle, ils restent admis.
#[test]
fn m2_canonical_and_hreflang_are_written_by_lingot_only() {
    let layout = LAYOUT
        .replace("lang=\"fr\"", "lang=\"{{request.lang}}\"")
        .replace(">Site<", ">{{t 'a'}}<");
    for (page, want) in [
        (
            "{{#head}}<link rel=\"canonical\" href=\"https://evil.test/\">{{/head}}",
            "`<link rel=\"canonical\">` written by hand",
        ),
        (
            "{{#head}}<link rel=\"alternate\" hreflang=\"de\" href=\"/docs\">{{/head}}",
            "`<link rel=\"alternate\" hreflang>` written by hand",
        ),
        (
            "{{#head}}<link hreflang=\"de\" rel=\"Alternate\" href=\"/docs\">{{/head}}",
            "written by hand",
        ),
    ] {
        let mut src = app(PATH_TOML, &layout, &format!("{page}<h1>{{{{t 'a'}}}}</h1>"));
        src.messages = vec![
            ("de.toml".into(), "a = \"A\"\n".into()),
            ("fr.toml".into(), "a = \"A\"\n".into()),
        ];
        refused(&src, "E0501", want);
    }
    // `rel="alternate"` sans `hreflang` (un flux, une autre version) reste.
    let mut src = app(
        PATH_TOML,
        &layout,
        "{{#head}}<link rel=\"alternate\" href=\"/docs\">{{/head}}<h1>{{t 'a'}}</h1>",
    );
    src.messages = vec![
        ("de.toml".into(), "a = \"A\"\n".into()),
        ("fr.toml".into(), "a = \"A\"\n".into()),
    ];
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
    let src = app(
        TOML,
        LAYOUT,
        "{{#head}}<link rel=\"canonical\" href=\"https://site.example/\">{{/head}}<h1>P</h1>",
    );
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
}

/// B4 : `public/` admet des sous-dossiers, trois niveaux au plus, bien
/// nommés.
#[test]
fn b4_public_has_bounded_subfolders() {
    let with = |names: &[&str]| {
        let mut src = app(TOML, LAYOUT, "<h1>P</h1>");
        src.publics = names.iter().map(|n| (n.to_string(), b"x".to_vec())).collect();
        src
    };
    let src = with(&["fonts/a.woff2", "img/logos/2026/l.png", ".well-known/security.txt"]);
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
    refused(&with(&["a/b/c/d/x.png"]), "E0108", "is not allowed");
    refused(&with(&["Fonts/a.woff2"]), "E0108", "is not allowed");
    refused(&with(&["a/b/c/d/"]), "E0108", "more than 3 levels deep");
    refused(&with(&["_x/"]), "E0108", "folder name");
}

const I18N_TOML: &str = "name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n[i18n]\nlanguages = \"fr en\"\npath = true\n[seo]\norigin = \"https://site.example\"\n";

fn i18n_app(templates: &[(&str, &str)]) -> SourceSet {
    SourceSet {
        toml: Some(I18N_TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: templates.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect(),
        messages: vec![
            ("en.toml".into(), "a = \"A\"\n".into()),
            ("fr.toml".into(), "a = \"A\"\n".into()),
        ],
        ..Default::default()
    }
}

const I18N_LAYOUT: &str = "<!doctype html><html lang=\"{{request.lang}}\"><head><meta charset=\"utf-8\">{{#head}}<title>{{t 'a'}}</title>{{/head}}</head><body class=\"s-{{request.section}}\">{{> content}}</body></html>";

/// B5 : `{{t}}` et `{{request.url}}` dans les balises d'Open Graph et de
/// Twitter ; leur texte écrit en dur se traduit (E0516).
#[test]
fn b5_open_graph_is_translated() {
    let page = "{{#head}}<meta property=\"og:title\" content=\"{{t 'a'}}\"><meta property=\"og:url\" content=\"{{request.url}}\"><meta name=\"twitter:description\" content=\"{{t 'a'}}\"><meta property=\"og:type\" content=\"website\">{{/head}}<h1>{{t 'a'}}</h1>";
    let src = i18n_app(&[("base.html", I18N_LAYOUT), ("p.html", page)]);
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
    let page = "{{#head}}<meta property=\"og:description\" content=\"Un texte en dur\">{{/head}}<h1>{{t 'a'}}</h1>";
    refused(
        &i18n_app(&[("base.html", I18N_LAYOUT), ("p.html", page)]),
        "E0516",
        "Un texte en dur",
    );
    // Une autre balise reste littérale.
    let page = "{{#head}}<meta property=\"og:image\" content=\"{{request.url}}\">{{/head}}<h1>{{t 'a'}}</h1>";
    refused(
        &i18n_app(&[("base.html", I18N_LAYOUT), ("p.html", page)]),
        "E0501",
        "interpolation in a `<meta>` tag",
    );
    // `request.url` demande `[seo] origin`.
    refused(&app(TOML, LAYOUT, "<h1>{{request.url}}</h1>"), "E0505", "`request.url`");
}

/// B6 : un gabarit par langue, `p.fr.html` et `p.en.html`, du texte en dur,
/// la même structure.
#[test]
fn b6_one_template_per_language() {
    let fr = "{{#head}}<meta name=\"description\" content=\"Résumé\">{{/head}}<h1>Bonjour</h1><p>Voir <a href=\"/docs#acces\">l'accès</a> {{post.summary}}.</p>";
    let en = "{{#head}}<meta name=\"description\" content=\"Summary\">{{/head}}<h1>Hello</h1><p>See <a href=\"/docs#access\">access</a> {{post.summary}}.</p>";
    let src = i18n_app(&[("base.html", I18N_LAYOUT), ("p.fr.html", fr), ("p.en.html", en)]);
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
    // Une langue manque.
    refused(
        &i18n_app(&[("base.html", I18N_LAYOUT), ("p.fr.html", fr)]),
        "E0506",
        "`templates/p.en.html` is missing",
    );
    // Le gabarit commun et une version.
    refused(
        &i18n_app(&[
            ("base.html", I18N_LAYOUT),
            ("p.html", "<h1>{{t 'a'}}</h1>"),
            ("p.fr.html", fr),
            ("p.en.html", en),
        ]),
        "E0506",
        "both exist",
    );
    // Structure différente : un lien, une valeur.
    let en2 = en.replace("/docs#access", "/other");
    refused(
        &i18n_app(&[("base.html", I18N_LAYOUT), ("p.fr.html", fr), ("p.en.html", &en2)]),
        "E0506",
        "differ by more than their text",
    );
    let en3 = en.replace(" {{post.summary}}", "");
    refused(
        &i18n_app(&[("base.html", I18N_LAYOUT), ("p.fr.html", fr), ("p.en.html", &en3)]),
        "E0506",
        "value `{{post.summary}}`",
    );
    // Une version sans `<h1>` reste refusée (règles de `[ui]`, E0520).
    // Rapport n° 53, m2 (changement de règle délibéré, noté dans les
    // décisions) : le `{{#head}}` d'une page remplace celui de la mise en
    // page, titre compris ; chaque version porte donc son `<title>`. Les
    // versions de ce test n'en avaient pas : elles sortaient sans titre.
    let titled = |s: &str| s.replace("{{#head}}", "{{#head}}<title>T</title>");
    let (fr, en) = (titled(fr), titled(en));
    let en4 = en.replace("<h1>Hello</h1>", "<p>Hello</p>");
    let ui = |en: &str| {
        let mut src = i18n_app(&[("base.html", I18N_LAYOUT), ("p.fr.html", &fr), ("p.en.html", en)]);
        src.toml = Some(format!("{I18N_TOML}[ui]\n"));
        errors(&src)
    };
    assert!(!ui(&en).iter().any(|e| e.0 == "E0520"), "{:?}", ui(&en));
    assert!(ui(&en4).iter().any(|e| e.0 == "E0520"), "{:?}", ui(&en4));
    let en5 = en.replace("<title>T</title>", "");
    assert!(ui(&en5).iter().any(|e| e.0 == "E0520"), "{:?}", ui(&en5));
}

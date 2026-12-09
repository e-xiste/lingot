//! Rapport n° 53 (9 décembre 2026), à la vérification :
//! - m1 : la même structure entre langues se lit dans l'analyse ;
//! - m2 : le `{{#head}}` d'une page porte son `<title>` (E0520) ;
//! - m3 : pas de formulaire d'action dans `404.html` ;
//! - m5 : `public/static`, `public/api`, `public/<langue>` refusés ;
//! - m6 : une meta d'adresse prend `{{request.url}}` ou `https://` ;
//! - m8 : pas d'erreur en cascade ;
//! - point 4 : E0516 sur une description nomme la clé à créer.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n[i18n]\nlanguages = \"fr en\"\npath = true\n[seo]\norigin = \"https://site.example\"\n";

const SOURCE: &str = "table posts (id id primary key, summary text not null);
view post(id id) returns one as select p.id, p.summary from posts p where p.id = :id;
policy post: public;
action ping() as begin end;
policy ping: public;
page \"/\" (id id = 1) load post = post(id => :id) render \"p.html\" layout \"base.html\";
page \"/x\" () render \"x.html\" layout \"base.html\";
";

const LAYOUT: &str = "<!doctype html><html lang=\"{{request.lang}}\"><head><meta charset=\"utf-8\">{{#head}}<title>{{t 'a'}}</title>{{/head}}</head><body>{{> content}}</body></html>";

const X: &str = "<h1>{{t 'a'}}</h1>";

fn app(templates: &[(&str, &str)]) -> SourceSet {
    let mut all: Vec<(String, String)> = vec![("base.html".into(), LAYOUT.into()), ("x.html".into(), X.into())];
    all.extend(templates.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: all,
        messages: vec![
            ("en.toml".into(), "a = \"A\"\n".into()),
            ("fr.toml".into(), "a = \"A\"\n".into()),
        ],
        ..Default::default()
    }
}

fn versions(fr: &str, en: &str) -> SourceSet {
    app(&[("p.fr.html", fr), ("p.en.html", en)])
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

fn ok(src: &SourceSet) {
    let errs = errors(src);
    assert!(errs.is_empty(), "{errs:?}");
}

/// m1 : les contournements du testeur (`cas-l1.txt`), chacun refusé par
/// une seule erreur E0506.
#[test]
fn m1_versions_are_compared_from_the_parsed_template() {
    let base = "<h1>Bonjour</h1><a href=\"/x\">a</a>";
    for (fr, en) in [
        ("<h1>Bonjour</h1><a href='/secret'>a</a>", base),
        ("<h1>Bonjour</h1><a\nhref=\"/secret\">a</a>", base),
        ("<h1>Bonjour</h1><a\thref=\"/secret\">a</a>", base),
        ("<h1>Bonjour</h1><a HREF=\"/secret\">a</a>", base),
        (
            "<h1>Bonjour</h1><img srcset=\"/secret 1x\" alt=\"\">",
            "<h1>Hello</h1><img alt=\"\">",
        ),
        (
            "<h1>Bonjour</h1><video poster=\"/secret\"></video>",
            "<h1>Hello</h1><video></video>",
        ),
        (
            "<h1>Bonjour</h1><object data=\"/secret\"></object>",
            "<h1>Hello</h1><object></object>",
        ),
        (
            "<h1>Bonjour</h1><iframe src=\"https://evil.example/\"></iframe>",
            "<h1>Hello</h1><iframe></iframe>",
        ),
        (
            "<h1>Bonjour</h1><a href=\"/x?a=1\">a</a>",
            "<h1>Hello</h1><a href=\"/x\">a</a>",
        ),
        (
            "<h1>Bonjour</h1>{{#if post.summary == 'x'}}<p>oui</p>{{/if}}",
            "<h1>Hello</h1><p>{{post.summary}}</p>",
        ),
        (
            "<h1>Bonjour</h1>{{#if post.summary == 'x'}}<p>oui</p>{{/if}}",
            "<h1>Hello</h1>{{#if post.summary == 'y'}}<p>yes</p>{{/if}}",
        ),
        (
            "<h1>Bonjour</h1><p class=\"a {{post.summary}}\">x</p>",
            "<h1>Hello</h1><p title=\"{{post.summary}}\">x</p>",
        ),
    ] {
        let errs = errors(&versions(fr, en));
        assert!(
            errs.len() == 1 && errs[0].0 == "E0506" && errs[0].1.contains("differ by more than their text"),
            "{fr} / {en}: {errs:?}"
        );
    }
    // Ce qui ne change rien pour le navigateur, et ce qui se traduit.
    ok(&versions(
        "<h1>Bonjour</h1><a href='/x#acces' class=\"b\">accès</a><a href=\"/_lingot/lang/en\">en</a>",
        "<h1>Hello</h1><A HREF=\"/x#access\" class=b>access</A><a href=\"/_lingot/lang/fr\">fr</a>",
    ));
    ok(&versions(
        "<h1>Bonjour</h1>{{#if post.summary == 'x'}}<p>oui</p>{{/if}}",
        "<h1>Hello</h1>{{#if post.summary == 'x'}}<p>yes, {{t 'a'}}</p>{{/if}}",
    ));
}

/// m1 : un blanc autour du `=` d'un attribut, que le navigateur lit.
#[test]
fn m1_spaces_around_the_equal_sign_are_refused() {
    refused(
        &app(&[("p.html", "<h1>{{t 'a'}}</h1><a href = \"/x\">{{t 'a'}}</a>")]),
        "E0501",
        "space before `=`",
    );
    refused(
        &app(&[("p.html", "<h1>{{t 'a'}}</h1><a href= \"/x\">{{t 'a'}}</a>")]),
        "E0501",
        "space after `=`",
    );
}

/// m2 : une version sans `<title>` dans son `{{#head}}` (`n17`), et une page
/// à `{{#head}}` sans titre.
#[test]
fn m2_a_page_head_carries_its_title() {
    let ui = |src: SourceSet| {
        let mut src = src;
        src.toml = Some(format!("{TOML}[ui]\n"));
        src
    };
    let fr = "{{#head}}<title>T</title>{{/head}}<h1>Bonjour</h1>";
    let en = "{{#head}}<meta name=\"robots\" content=\"noindex\">{{/head}}<h1>Hello</h1>";
    refused(&ui(versions(fr, en)), "E0520", "without `<title>`");
    refused(
        &ui(app(&[(
            "p.html",
            "{{#head}}<meta name=\"robots\" content=\"noindex\">{{/head}}<h1>{{t 'a'}}</h1>",
        )])),
        "E0520",
        "without `<title>`",
    );
    ok(&ui(versions(fr, &fr.replace("Bonjour", "Hello"))));
    // Sans bloc, la page garde le titre de la mise en page.
    ok(&ui(app(&[("p.html", "<h1>{{t 'a'}}</h1>")])));
}

/// m3 : un formulaire d'action dans `404.html` (`f04`), ou dans une de ses
/// inclusions ; un formulaire `get` reste admis.
#[test]
fn m3_no_action_form_in_the_not_found_page() {
    let page = ("p.html", "<h1>{{t 'a'}}</h1>");
    refused(
        &app(&[
            page,
            (
                "404.html",
                "<h1>{{t 'a'}}</h1><form lingot-action=\"ping\"><button>{{t 'a'}}</button></form>",
            ),
        ]),
        "E0506",
        "never able to send it",
    );
    refused(
        &app(&[
            page,
            ("404.html", "<h1>{{t 'a'}}</h1>{{> f}}"),
            (
                "_f.html",
                "<form lingot-action=\"ping\"><button>{{t 'a'}}</button></form>",
            ),
        ]),
        "E0506",
        "never able to send it",
    );
    ok(&app(&[
        page,
        (
            "404.html",
            "<h1>{{t 'a'}}</h1><form method=\"get\" action=\"/x\"><button>{{t 'a'}}</button></form>",
        ),
    ]));
}

/// m5 : un dossier de `public/` qui recouvre `/static/`, `/api/` ou une
/// langue.
#[test]
fn m5_public_folders_do_not_cover_lingot_or_a_language() {
    for name in ["static/site.css", "api/x.txt", "en/x.txt", "fr/x.txt"] {
        let mut src = app(&[("p.html", "<h1>{{t 'a'}}</h1>")]);
        src.publics = vec![(name.into(), b"x".to_vec())];
        refused(&src, "E0108", "covers");
    }
    let mut src = app(&[("p.html", "<h1>{{t 'a'}}</h1>")]);
    src.publics = vec![("fonts/x.txt".into(), b"x".to_vec())];
    ok(&src);
}

/// m6 : `og:url` et les meta d'adresse (`h03`, `h09i`).
#[test]
fn m6_address_metas_take_the_page_address_or_https() {
    let page = |meta: &str| {
        app(&[(
            "p.html",
            &format!("{{{{#head}}}}{meta}{{{{/head}}}}<h1>{{{{t 'a'}}}}</h1>"),
        )])
    };
    for meta in [
        "<meta property=\"og:url\" content=\"{{post.summary}}\">",
        "<meta property=\"og:url\" content=\"javascript:{{request.url}}\">",
        "<meta property=\"og:url\" content=\"javascript:alert(1)\">",
        "<meta property=\"og:url\" content=\"/relative\">",
        "<meta property=\"og:image\" content=\"http://site.example/a.png\">",
        "<meta name=\"twitter:image\" content=\" https://site.example/a.png\">",
        "<meta property=\"og:image\" content=\"https:///a.png\">",
    ] {
        refused(&page(meta), "E0501", "neither `{{request.url}}`");
    }
    for meta in [
        "<meta property=\"og:url\" content=\"{{request.url}}\">",
        "<meta property=\"og:image\" content=\"https://site.example/static/cover.png\">",
        "<meta name=\"twitter:image\" content=\"HTTPS://site.example/a.png\">",
    ] {
        ok(&page(meta));
    }
}

/// m8 : une seule erreur pour une version qui manque ou qui diffère, ni
/// « does not exist » ni E0516 sur le texte de l'autre version.
#[test]
fn m8_no_cascade_from_versions() {
    let errs = errors(&app(&[("p.fr.html", "<h1>Bonjour tout le monde</h1>")]));
    assert!(
        errs.len() == 1 && errs[0].0 == "E0506" && errs[0].1.contains("is missing"),
        "{errs:?}"
    );
    let errs = errors(&versions(
        "<h1>Bonjour tout le monde</h1><a href=\"/x\">a</a>",
        "<h1>Hello world</h1>",
    ));
    assert!(errs.len() == 1 && errs[0].1.contains("differ"), "{errs:?}");
    let errs = errors(&app(&[
        ("p.html", "<h1>{{t 'a'}}</h1>"),
        ("p.fr.html", "<h1>Bonjour tout le monde</h1>"),
        ("p.en.html", "<h1>Hello world</h1>"),
    ]));
    assert!(errs.len() == 1 && errs[0].1.contains("both exist"), "{errs:?}");
    // Un sous-dossier de `templates/` n'est pas lu : la correction le dit.
    let mut src = app(&[]);
    src.files = vec![(
        "app.lingot".into(),
        SOURCE.replace("render \"p.html\"", "render \"sub/p.html\""),
    )];
    refused(&src, "E0506", "does not exist");
    let errs = errors(&src);
    assert!(errs.iter().any(|e| e.2.contains("not its subfolders")), "{errs:?}");
}

/// Point 4 : changement cassant de B5 (rapport n° 52). Une description
/// écrite en dur (le CRM du testeur 50) ; E0516 nomme la clé et la balise.
#[test]
fn a_literal_description_names_the_key_to_create() {
    let layout = LAYOUT.replace(
        "<title>",
        "<meta name=\"description\" content=\"Carnet de contacts et relances\"><title>",
    );
    let mut src = app(&[("p.html", "<h1>{{t 'a'}}</h1>")]);
    src.templates[0].1 = layout;
    let errs = errors(&src);
    let e = errs.iter().find(|e| e.0 == "E0516").expect("E0516");
    assert!(e.1.contains("<meta name=\"description\">"), "{e:?}");
    assert!(
        e.2.contains("`meta.description = \"Carnet de contacts et relances\"`")
            && e.2.contains("content=\"{{t 'meta.description'}}\"")
            && e.2.contains("messages/fr.toml"),
        "{e:?}"
    );
}

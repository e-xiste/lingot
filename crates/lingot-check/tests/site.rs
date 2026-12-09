//! Sites publics (9 décembre 2026) : ce que la vérification refuse et ce
//! qu'elle prépare pour la langue dans le chemin (`[i18n] path = true`),
//! les pages `cache`, les fichiers de `public/` et le sitemap.

use lingot_check::ir::{Op, Program};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"site\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/s.redb\"\n[i18n]\nlanguages = \"fr en\"\npath = true\n[seo]\norigin = \"https://site.example\"\n";

const SOURCE: &str = "
table notes (id id primary key, owner id references auth_user(id) on delete cascade, title text not null, doc file);
view all_notes() as select n.id, n.title from notes n order by n.id limit 20 scan (notes);
policy all_notes: public;
view mine() as select n.id, n.title from notes n where n.owner = session.user_id order by n.id limit 20;
policy mine: authenticated;
view doc(id id) returns one as select n.doc from notes n where n.id = :id;
policy doc: public;
download \"/files/{id}\" (id id) from doc(id => :id);
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/docs\" () load notes = all_notes() cache interval '1 hour' render \"docs.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a href=\"/docs\">{{t 'nav.docs'}}</a><a href=\"/_lingot/lang/en\">{{t 'lang.en'}}</a>{{> content}}</body></html>";
const LOGIN: &str = "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>";
const DOCS: &str = "{{#each notes.rows as n}}<p><a href=\"/files/{{n.id}}\">{{n.title}}</a></p>{{/each}}";

const FR: &str = "app.name = \"Site\"\nnav.docs = \"Docs\"\nlang.en = \"English\"\nlogin.go = \"Entrer\"\n";
const EN: &str = "app.name = \"Site\"\nnav.docs = \"Docs\"\nlang.en = \"English\"\nlogin.go = \"Sign in\"\n";

fn app(toml: &str, extra: &str, docs: &str, publics: &[(&str, &str)]) -> SourceSet {
    SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{SOURCE}\n{extra}"))],
        templates: vec![
            ("base.html".into(), BASE.into()),
            ("docs.html".into(), docs.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        messages: vec![("en.toml".into(), EN.into()), ("fr.toml".into(), FR.into())],
        publics: publics
            .iter()
            .map(|(n, b)| (n.to_string(), b.as_bytes().to_vec()))
            .collect(),
        ..Default::default()
    }
}

fn codes(src: &SourceSet) -> Vec<(&'static str, String)> {
    check(src).errors.into_iter().map(|e| (e.code, e.message)).collect()
}

fn program(src: &SourceSet) -> Program {
    let res = check(src);
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    res.program.unwrap()
}

fn has(ops: &[Op], want: &Op) -> usize {
    ops.iter()
        .map(|op| match op {
            Op::If { then, els, .. } => has(then, want) + has(els, want),
            Op::Each { body, els, .. } => has(body, want) + has(els, want),
            Op::Form { attrs, then, .. } => has(attrs, want) + then.as_deref().map_or(0, |t| has(t, want)),
            op => usize::from(op == want),
        })
        .sum()
}

#[test]
fn links_to_pages_get_the_language_and_files_do_not() {
    let p = program(&app(TOML, "", DOCS, &[]));
    let docs = p.pages.iter().find(|x| x.path == "/docs").unwrap();
    // `/docs` dans la mise en page ; pas `/files/{id}` (un téléchargement).
    assert_eq!(has(&docs.template, &Op::LangPrefix), 1, "{:?}", docs.template);
    assert_eq!(has(&docs.template, &Op::LangHref(1)), 1);
    assert_eq!(has(&docs.template, &Op::HeadLinks), 1);
    assert_eq!(docs.cache, Some(3600));
    // Sans la langue dans le chemin, rien de tout cela.
    let plain = TOML
        .replace("path = true\n", "")
        .replace("[seo]\norigin = \"https://site.example\"\n", "");
    let src = app(&plain, "", DOCS, &[]);
    let errs = codes(&src);
    // Deux langues sans chemin : la langue vient d'un cookie, pas de cache.
    assert!(
        errs.iter().any(|e| e.0 == "E0523" && e.1.contains("cookie")),
        "{errs:?}"
    );
    let src = app(&plain, "", DOCS, &[]);
    let mut src = src;
    src.files[0].1 = src.files[0].1.replace(" cache interval '1 hour'", "");
    let p = program(&src);
    let docs = p.pages.iter().find(|x| x.path == "/docs").unwrap();
    assert_eq!(has(&docs.template, &Op::LangPrefix), 0);
    assert_eq!(has(&docs.template, &Op::HeadLinks), 0);
    assert_eq!(docs.cache, None);
}

#[test]
fn a_cached_page_must_be_the_same_for_everyone() {
    let refused = |extra: &str, docs: &str, why: &str| {
        let errs = codes(&app(TOML, extra, docs, &[]));
        assert!(
            errs.iter().any(|e| e.0 == "E0523" && e.1.contains(why)),
            "{extra} / {docs}: {errs:?}"
        );
    };
    refused(
        "page \"/a\" () authenticated cache interval '1 minute' render \"docs.html\" layout \"base.html\";",
        "<p>{{t 'nav.docs'}}</p>",
        "authenticated",
    );
    refused(
        "page \"/a\" () load notes = mine() cache interval '1 minute' render \"docs.html\" layout \"base.html\";",
        DOCS,
        "mine",
    );
    refused(
        "page \"/a\" () cache interval '1 minute' render \"login.html\" layout \"base.html\";",
        "",
        "form",
    );
    refused("", "{{#if session.user_id}}<p>{{t 'nav.docs'}}</p>{{/if}}", "session");
    refused(
        "",
        "{{#if request.error}}<p>{{request.error}}</p>{{/if}}",
        "request.error",
    );
    refused("", "<p>{{request.result.id}}</p>", "request.result");
    refused("", "<ul lingot-live><li>{{t 'nav.docs'}}</li></ul>", "lingot-live");
    refused(
        "page \"/a\" () cache interval '2 days' render \"docs.html\" layout \"base.html\";",
        "",
        "seconds",
    );
}

#[test]
fn the_language_in_the_path_is_checked() {
    // Une page sous un code de langue.
    let errs = codes(&app(TOML, "page \"/en/about\" () render \"login.html\";", DOCS, &[]));
    assert!(errs.iter().any(|e| e.0 == "E0508" && e.1.contains("`en`")), "{errs:?}");
    // Une page déclarée deux fois.
    let errs = codes(&app(TOML, "page \"/docs\" () render \"login.html\";", DOCS, &[]));
    assert!(errs.iter().any(|e| e.0 == "E0508"), "{errs:?}");
    // Un lien de langue avec une requête.
    let mut src = app(TOML, "", DOCS, &[]);
    src.templates[0].1 = BASE.replace("/_lingot/lang/en", "/_lingot/lang/en?then={{request.path}}");
    let errs = codes(&src);
    assert!(errs.iter().any(|e| e.0 == "E0515"), "{errs:?}");
    // Sans origine, ou avec une seule langue.
    let no_origin = TOML.replace("[seo]\norigin = \"https://site.example\"\n", "");
    let errs = codes(&app(&no_origin, "", DOCS, &[]));
    assert!(
        errs.iter().any(|e| e.0 == "E0130" && e.1.contains("origin")),
        "{errs:?}"
    );
    let bad_origin = TOML.replace("https://site.example", "https://site.example/fr");
    let errs = codes(&app(&bad_origin, "", DOCS, &[]));
    assert!(
        errs.iter().any(|e| e.0 == "E0130" && e.1.contains("origin")),
        "{errs:?}"
    );
    let one = TOML.replace("\"fr en\"", "\"fr\"");
    let errs = codes(&app(&one, "", DOCS, &[]));
    assert!(
        errs.iter().any(|e| e.0 == "E0130" && e.1.contains("two languages")),
        "{errs:?}"
    );
}

#[test]
fn files_of_public_and_the_sitemap_are_checked() {
    let ok = program(&app(
        TOML,
        "",
        DOCS,
        &[(".well-known/security.txt", "x"), ("robots.txt", "User-agent: *\n")],
    ));
    let names: Vec<&str> = ok.publics.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, [".well-known/security.txt", "robots.txt"]);
    let refused = |files: &[(&str, &str)], toml: &str, why: &str| {
        let errs = codes(&app(
            toml,
            "page \"/humans.txt\" () render \"login.html\";",
            DOCS,
            files,
        ));
        assert!(
            errs.iter().any(|e| e.0 == "E0108" && e.1.contains(why)),
            "{files:?}: {errs:?}"
        );
    };
    refused(&[("index.html", "<p>")], TOML, "extension");
    refused(&[("app.js", "x")], TOML, "extension");
    refused(&[("docs/", "")], TOML, "folder");
    refused(&[("Robots.txt", "x")], TOML, "not allowed");
    refused(&[("humans.txt", "x")], TOML, "same address");
    let sitemap = format!("{TOML}sitemap = true\n");
    refused(&[("sitemap.xml", "<urlset/>")], &sitemap, "sitemap");
    let p = program(&app(&sitemap, "", DOCS, &[]));
    let map = p.publics.iter().find(|f| f.name == "sitemap.xml").unwrap();
    let xml = String::from_utf8(map.body.clone()).unwrap();
    assert!(xml.contains("<loc>https://site.example/docs</loc>"), "{xml}");
    assert!(xml.contains("<loc>https://site.example/en/docs</loc>"), "{xml}");
    assert!(
        xml.contains("hreflang=\"x-default\" href=\"https://site.example/docs\""),
        "{xml}"
    );
    assert!(!xml.contains("/login"), "{xml}");
    // Rien à lister : refusé.
    let mut src = app(&sitemap, "", DOCS, &[]);
    src.files[0].1 = src.files[0].1.replace(" cache interval '1 hour'", "");
    let errs = codes(&src);
    assert!(
        errs.iter().any(|e| e.0 == "E0130" && e.1.contains("sitemap")),
        "{errs:?}"
    );
}

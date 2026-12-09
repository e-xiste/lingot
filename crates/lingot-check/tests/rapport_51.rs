//! Rapport n° 51 (9 décembre 2026) : attaque des sites publics.
//! - C1 : une lecture de `session.user_id` dans un `order by`, un
//!   `group by` ou le `filter (where ...)` d'un agrégat, directe, par un
//!   prédicat ou par une fonction, échappait à E0523 ;
//! - Mo1, m5 : `public/` et `static/` liens symboliques, ou fichiers ;
//! - m1 : un `download` et un fichier de `public/` à la même adresse ;
//! - m3 : liens non normalisés, `<link rel="prev|next|alternate">` ;
//! - m4, m6 : message d'un lien de langue à ancre, `formmethod` ;
//! - `{{#head}}` : `<title>` et `<meta name="description">` d'une page.

use lingot_check::ir::{Op, Program};
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n";

const TABLE: &str = "table items (id id primary key, owner id not null references auth_user(id) on delete cascade, title text not null);\n";

const BASE: &str = "<!doctype html><html lang=\"fr\"><head><title>T</title></head><body>{{> content}}</body></html>";

fn app(source: &str, templates: &[(&str, &str)]) -> SourceSet {
    let mut tpl: Vec<(String, String)> = vec![
        ("base.html".into(), BASE.into()),
        ("p.html".into(), "<h1>P</h1>".into()),
    ];
    for (n, t) in templates {
        tpl.retain(|x| x.0 != *n);
        tpl.push((n.to_string(), t.to_string()));
    }
    SourceSet {
        toml: Some(TOML.to_string()),
        files: vec![("app.lingot".into(), format!("{TABLE}{source}"))],
        templates: tpl,
        ..Default::default()
    }
}

fn errors(src: &SourceSet) -> Vec<(&'static str, String)> {
    check(src).errors.into_iter().map(|e| (e.code, e.message)).collect()
}

fn program(src: &SourceSet) -> Program {
    let res = check(src);
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    res.program.unwrap()
}

/// Chaque position d'une lecture de la session que l'analyse doit voir :
/// (nom, déclarations avant la vue, vue).
const READS: &[(&str, &str, &str)] = &[
    (
        "order by expression",
        "",
        "view v() as select i.id, i.title from items i order by i.owner = session.user_id, i.id limit 10 scan (items);",
    ),
    (
        "order by case",
        "",
        "view v() as select i.id from items i order by case when i.owner = session.user_id then 0 else 1 end, i.id limit 10 scan (items);",
    ),
    (
        "order by predicate",
        "predicate mine(o id) as :o = session.user_id;",
        "view v() as select i.id from items i order by mine(i.owner), i.id limit 10 scan (items);",
    ),
    (
        "order by function",
        "function me() as session.user_id;",
        "view v() as select i.id from items i order by i.owner = me(), i.id limit 10 scan (items);",
    ),
    (
        "order by of an array",
        "",
        "view v() as select i.id, array(select j.id from items j where j.owner = i.owner order by j.id = session.user_id, j.id limit 5) as m from items i order by i.id limit 10 scan (items);",
    ),
    (
        // Une ligne au plus : le tri n'a pas d'effet, mais la source lit la
        // session (cas `w6_array_order` du testeur).
        "order by of a single-row array",
        "",
        "view v() as select i.id, array(select j.id from items j where j.id = i.id order by j.owner = session.user_id, j.id limit 5) as m from items i order by i.id limit 10 scan (items);",
    ),
    (
        "group by",
        "",
        "view v() as select i.owner = session.user_id as m, count(i.id) as n from items i group by i.owner = session.user_id order by m limit 10 scan (items);",
    ),
    (
        "filter of an aggregate",
        "",
        "view v() returns one as select count(i.id) filter (where i.owner = session.user_id) as n from items i scan (items);",
    ),
    (
        "filter on auth_user",
        "",
        "view v() returns one as select max(u.email) filter (where u.id = session.user_id) as me from auth_user u scan (auth_user);",
    ),
    (
        "filter by predicate",
        "predicate mine(o id) as :o = session.user_id;",
        "view v() returns one as select max(i.title) filter (where mine(i.owner)) as t from items i scan (items);",
    ),
    (
        "filter by function",
        "function me() as session.user_id;",
        "view v() returns one as select min(i.title) filter (where i.owner = me()) as t from items i scan (items);",
    ),
    (
        "filter with a parameter",
        "",
        "view v(k id = 1) returns one as select count(i.id) filter (where i.owner = session.user_id) as n from items i where i.id = :k;",
    ),
    (
        "scalar subquery in select",
        "",
        "view v() returns one as select (select count(j.id) from items j where j.id = i.id and j.owner = session.user_id) as n from items i where i.id = 1;",
    ),
    (
        "where",
        "",
        "view v() as select i.id from items i where i.owner = session.user_id order by i.id limit 10;",
    ),
];

/// C1, analyse : chaque position est refusée avec `cache` (E0523), et la
/// fonction partagée `View::reads_session` la voit.
#[test]
fn every_read_of_the_session_is_seen_wherever_it_is() {
    for (what, before, view) in READS {
        let page = "page \"/\" () load x = v() cache interval '1 hour' render \"p.html\" layout \"base.html\";";
        let src = app(&format!("{before}\n{view}\npolicy v: public;\n{page}"), &[]);
        let errs = errors(&src);
        assert!(
            errs.iter().any(|(c, m)| *c == "E0523" && m.contains("view `v`")),
            "{what}: {errs:?}"
        );
        // Sans `cache`, la vue compile : la fonction partagée la juge.
        let plain = app(
            &format!(
                "{before}\n{view}\npolicy v: public;\npage \"/\" () load x = v() render \"p.html\" layout \"base.html\";"
            ),
            &[],
        );
        let p = program(&plain);
        let v = p.views.iter().find(|v| v.name == "v").unwrap();
        assert!(v.reads_session(), "{what}");
        assert!(v.reads_session_user(), "{what}");
    }
}

/// Le chargement d'une mise en page compte aussi.
#[test]
fn a_layout_load_that_filters_by_the_session_is_refused() {
    let src = app(
        "view v() returns one as select max(i.title) filter (where i.owner = session.user_id) as me from items i where i.id = 1;
policy v: public;
layout \"base.html\" load me = v();
page \"/\" () cache interval '1 hour' render \"p.html\" layout \"base.html\";",
        &[],
    );
    let errs = errors(&src);
    assert!(errs.iter().any(|(c, _)| *c == "E0523"), "{errs:?}");
}

/// Une vue publique qui ne lit pas la session reste admise, et
/// `reads_session` ne la voit pas : l'analyse ne refuse pas à tort.
#[test]
fn a_public_view_without_the_session_is_still_cached() {
    let src = app(
        "view v() as select i.id, i.title, count(i.id) filter (where i.title = 'x') as n from items i group by i.id, i.title order by i.title, i.id limit 10 scan (items);
policy v: public;
page \"/\" () load x = v() cache interval '1 hour' render \"p.html\" layout \"base.html\";",
        &[],
    );
    let p = program(&src);
    assert!(!p.views.iter().find(|v| v.name == "v").unwrap().reads_session());
    assert_eq!(p.pages[0].cache, Some(3600));
}

fn temp_app(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("lingot-r51-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("app/templates")).unwrap();
    std::fs::write(dir.join("app/lingot.toml"), TOML).unwrap();
    std::fs::write(
        dir.join("app/app.lingot"),
        format!("{TABLE}page \"/\" () render \"p.html\" layout \"base.html\";\n"),
    )
    .unwrap();
    std::fs::write(dir.join("app/templates/base.html"), BASE).unwrap();
    std::fs::write(dir.join("app/templates/p.html"), "<h1>P</h1>").unwrap();
    std::fs::create_dir_all(dir.join("outside")).unwrap();
    std::fs::write(dir.join("outside/secret.txt"), "SECRET-OUTSIDE").unwrap();
    std::fs::write(dir.join("outside/passwd.txt"), "x").unwrap();
    dir
}

/// Mo1 : `public/` ou `static/` lien symbolique vers un dossier hors de
/// l'application : refusé (E0108), sans rien lire du dossier lié, pas même
/// les noms de ses fichiers. m5 : `public` fichier ordinaire, refusé aussi.
#[cfg(unix)]
#[test]
fn public_and_static_must_be_real_folders() {
    for dir_name in ["public", "static"] {
        let dir = temp_app(&format!("link-{dir_name}"));
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("app").join(dir_name)).unwrap();
        let src = SourceSet::load(&dir.join("app")).unwrap();
        assert!(
            src.publics.is_empty() && src.statics.is_empty(),
            "{dir_name}: nothing read"
        );
        let errs = errors(&src);
        assert!(
            errs.iter()
                .any(|(c, m)| *c == "E0108" && *m == format!("`{dir_name}/` is a symbolic link")),
            "{dir_name}: {errs:?}"
        );
        assert!(
            !errs.iter().any(|(_, m)| m.contains("secret") || m.contains("passwd")),
            "{errs:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    for dir_name in ["public", "static"] {
        let dir = temp_app(&format!("file-{dir_name}"));
        std::fs::write(dir.join("app").join(dir_name), "not a folder").unwrap();
        let errs = errors(&SourceSet::load(&dir.join("app")).unwrap());
        assert!(
            errs.iter()
                .any(|(c, m)| *c == "E0108" && *m == format!("`{dir_name}` is a file, not a folder")),
            "{dir_name}: {errs:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
    // Un vrai dossier passe.
    let dir = temp_app("real");
    std::fs::create_dir_all(dir.join("app/public")).unwrap();
    std::fs::write(dir.join("app/public/robots.txt"), "User-agent: *\n").unwrap();
    let src = SourceSet::load(&dir.join("app")).unwrap();
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
    let _ = std::fs::remove_dir_all(&dir);
}

/// m1 : un `download` et un fichier de `public/` à la même adresse.
#[test]
fn a_download_and_a_public_file_cannot_share_an_address() {
    let mut src = app(
        "table d (id id primary key, f file);
view df(id id) returns one as select x.f from d x where x.id = :id;
policy df: public;
download \"/robots.txt\" () from df(id => 1);
page \"/\" () render \"p.html\" layout \"base.html\";",
        &[],
    );
    src.publics = vec![("robots.txt".into(), b"User-agent: *\n".to_vec())];
    let errs = errors(&src);
    assert!(
        errs.iter()
            .any(|(c, m)| *c == "E0108" && m.contains("download \"/robots.txt\"")),
        "{errs:?}"
    );
}

const PATH_TOML: &str = "name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n[i18n]\nlanguages = \"fr de\"\npath = true\n[seo]\norigin = \"https://site.example\"\n";

fn path_app(source: &str, templates: &[(&str, &str)]) -> SourceSet {
    let mut src = app(source, templates);
    src.toml = Some(PATH_TOML.to_string());
    src.messages = vec![
        ("de.toml".into(), "a = \"A\"\n".into()),
        ("fr.toml".into(), "a = \"A\"\n".into()),
    ];
    src.templates = src
        .templates
        .into_iter()
        .map(|(n, t)| {
            let t = t.replace("lang=\"fr\"", "lang=\"{{request.lang}}\"");
            (n, t.replace(">T<", ">{{t 'a'}}<").replace(">P<", ">{{t 'a'}}<"))
        })
        .collect();
    src
}

fn count(ops: &[Op], want: &Op) -> usize {
    ops.iter()
        .map(|op| match op {
            Op::If { then, els, .. } => count(then, want) + count(els, want),
            Op::Each { body, els, .. } => count(body, want) + count(els, want),
            op => usize::from(op == want),
        })
        .sum()
}

fn text(ops: &[Op]) -> String {
    ops.iter()
        .map(|op| match op {
            Op::Text(t) => t.clone(),
            Op::LangPrefix => "[L]".into(),
            _ => String::new(),
        })
        .collect()
}

/// m3 : la forme normale d'une adresse avant le préfixe ; `<link rel>`
/// `prev`, `next` et `alternate` vers une page sont préfixés, les autres
/// `<link>` jamais.
#[test]
fn links_are_normalized_then_prefixed() {
    let src = path_app(
        "page \"/docs\" () render \"p.html\" layout \"base.html\";\npage \"/\" () render \"p.html\" layout \"base.html\";",
        &[(
            "p.html",
            "<h1>{{t 'a'}}</h1><a href=\"/./docs\">{{t 'a'}}</a><a href=\"/p/../docs\">{{t 'a'}}</a><a href=\"/%64ocs?x=%64\">{{t 'a'}}</a><a href=\"/docs/%2F\">{{t 'a'}}</a>",
        )],
    );
    let p = program(&src);
    let page = p.pages.iter().find(|x| x.path == "/docs").unwrap();
    let t = text(&page.template);
    // `/./docs` et `/p/../docs` ; `/%64ocs?x=%64` ci-dessous.
    assert_eq!(t.matches("href=\"[L]/docs\"").count(), 2, "{t}");
    // Après `?`, rien ne change ; `%2F` n'est pas un caractère non réservé.
    assert!(t.contains("href=\"[L]/docs?x=%64\""), "{t}");
    assert!(t.contains("href=\"/docs/%2F\""), "{t}");

    let head = "<!doctype html><html lang=\"{{request.lang}}\"><head><title>T</title><link rel=\"next\" href=\"/docs\"><link href=\"/docs\" rel=\"prev\"><link rel=\"alternate\" href=\"/docs\"><link rel=\"icon\" href=\"/docs\"><link rel=\"alternate stylesheet\" href=\"/docs\"></head><body>{{> content}}</body></html>";
    let src = path_app(
        "page \"/\" () render \"p.html\" layout \"base.html\";\npage \"/docs\" () render \"p.html\" layout \"base.html\";",
        &[("base.html", head), ("p.html", "<h1>{{t 'a'}}</h1>")],
    );
    let p = program(&src);
    let t = text(&p.pages[0].template);
    for kept in [
        "rel=\"next\" href=\"[L]/docs\"",
        "href=\"[L]/docs\" rel=\"prev\"",
        "rel=\"alternate\" href=\"[L]/docs\"",
        "rel=\"icon\" href=\"/docs\"",
        "rel=\"alternate stylesheet\" href=\"/docs\"",
    ] {
        assert!(t.contains(kept), "{kept}: {t}");
    }

    // Un `..` après une interpolation retirerait une valeur inconnue.
    let src = path_app(
        "page \"/p/{id}\" (id id) render \"p.html\" layout \"base.html\";",
        &[("p.html", "<h1>{{t 'a'}}</h1><a href=\"/p/{{id}}/../x\">{{t 'a'}}</a>")],
    );
    let errs = errors(&src);
    assert!(
        errs.iter().any(|(c, m)| *c == "E0502" && m.contains("`..`")),
        "{errs:?}"
    );
}

/// m4 : le message nomme l'ancre.
#[test]
fn a_language_link_with_an_anchor_says_so() {
    let src = path_app(
        "page \"/\" () render \"p.html\" layout \"base.html\";",
        &[(
            "p.html",
            "<h1>{{t 'a'}}</h1><a href=\"/_lingot/lang/de#x\">{{t 'a'}}</a>",
        )],
    );
    let errs = errors(&src);
    assert!(
        errs.iter().any(|(c, m)| *c == "E0515" && m.contains("an anchor")),
        "{errs:?}"
    );
}

/// m6 : un bouton qui poste hors d'un formulaire `lingot-action`, ou qui
/// change la méthode d'un tel formulaire.
#[test]
fn formmethod_never_posts_outside_an_action() {
    for (tpl, want) in [
        (
            "<h1>P</h1><form method=\"get\" action=\"/\"><button formaction=\"/_action/a\" formmethod=\"post\">go</button></form>",
            "other than `get`",
        ),
        (
            "<h1>P</h1><form method=\"get\" action=\"/\"><button formmethod=\"{{request.path}}\">go</button></form>",
            "other than `get`",
        ),
        (
            "<h1>P</h1><form lingot-action=\"auth_logout\"><button formmethod=\"get\">go</button></form>",
            "in a `lingot-action` form",
        ),
    ] {
        let src = app(
            "page \"/\" () render \"p.html\" layout \"base.html\";",
            &[("p.html", tpl)],
        );
        let errs = errors(&src);
        assert!(
            errs.iter().any(|(c, m)| *c == "E0507" && m.contains(want)),
            "{tpl}: {errs:?}"
        );
    }
    // `formmethod="get"` hors d'une action reste permis.
    let src = app(
        "page \"/\" () render \"p.html\" layout \"base.html\";",
        &[(
            "p.html",
            "<h1>P</h1><form method=\"get\" action=\"/\"><button formmethod=\"get\">go</button></form>",
        )],
    );
    assert!(errors(&src).is_empty(), "{:?}", errors(&src));
}

const HEAD_LAYOUT: &str = "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\">{{#head}}<title>Site</title><meta name=\"description\" content=\"Default\">{{/head}}</head><body>{{> content}}</body></html>";

/// `{{#head}}` : la page remplace le titre et la description de la mise en
/// page ; une page sans bloc garde ceux par défaut.
#[test]
fn a_page_head_replaces_the_layout_head() {
    let src = app(
        "view one(id id) returns one as select i.title from items i where i.id = :id;
policy one: public;
page \"/\" () render \"a.html\" layout \"base.html\";
page \"/a\" () render \"a.html\" layout \"base.html\";
page \"/b/{id}\" (id id) load it = one(id => :id) render \"b.html\" layout \"base.html\";",
        &[
            ("base.html", HEAD_LAYOUT),
            ("a.html", "<h1>A</h1>"),
            (
                "b.html",
                "{{#head}}<title>{{it.title}} | Site</title><meta content=\"{{it.title}}\" name=\"description\">{{/head}}<h1>{{it.title}}</h1>",
            ),
        ],
    );
    let p = program(&src);
    let a = text(&p.pages.iter().find(|x| x.path == "/a").unwrap().template);
    assert!(
        a.contains("<title>Site</title><meta name=\"description\" content=\"Default\">"),
        "{a}"
    );
    let b = &p.pages.iter().find(|x| x.path == "/b/{id}").unwrap().template;
    let bt = text(b);
    assert!(!bt.contains("Default") && !bt.contains("<title>Site"), "{bt}");
    assert!(
        bt.starts_with("<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><title>"),
        "{bt}"
    );
    // La valeur dans `content` est échappée comme un attribut.
    assert!(
        b.iter()
            .any(|op| matches!(op, Op::Out { ctx, .. } if *ctx == lingot_check::ir::EscCtx::Attr)),
        "{b:?}"
    );
    // Rien du bloc dans le corps de la page.
    assert_eq!(bt.matches("<title>").count(), 1, "{bt}");
    assert_eq!(count(b, &Op::Slot), 0);
}

#[test]
fn head_blocks_and_meta_interpolations_are_bounded() {
    let page = "page \"/\" () render \"p.html\" layout \"base.html\";";
    for (layout, tpl, code, want) in [
        // Une page à `{{#head}}` sous une mise en page qui n'en a pas.
        (
            BASE,
            "{{#head}}<title>X</title>{{/head}}<h1>P</h1>",
            "E0506",
            "has none to replace",
        ),
        // Autre chose que `<title>`, `<meta>`, `<link>`.
        (
            HEAD_LAYOUT,
            "{{#head}}<p>x</p>{{/head}}<h1>P</h1>",
            "E0506",
            "`<p>` in `{{#head}}`",
        ),
        // Dans un bloc.
        (
            HEAD_LAYOUT,
            "{{#if request.path}}{{#head}}<title>X</title>{{/head}}{{/if}}<h1>P</h1>",
            "E0506",
            "inside a block",
        ),
        // Deux fois.
        (
            HEAD_LAYOUT,
            "{{#head}}<title>X</title>{{/head}}{{#head}}<title>Y</title>{{/head}}<h1>P</h1>",
            "E0506",
            "second",
        ),
        // Une inclusion.
        (HEAD_LAYOUT, "{{#head}}{{> x}}{{/head}}<h1>P</h1>", "E0506", "inclusion"),
        // Une interpolation dans un `<meta>` qui n'est pas une description.
        (
            HEAD_LAYOUT,
            "{{#head}}<meta http-equiv=\"refresh\" content=\"0;url={{request.path}}\">{{/head}}<h1>P</h1>",
            "E0501",
            "`<meta>`",
        ),
        (
            HEAD_LAYOUT,
            "{{#head}}<meta name=\"description\" http-equiv=\"refresh\" content=\"{{request.path}}\">{{/head}}<h1>P</h1>",
            "E0501",
            "`<meta>`",
        ),
        (
            HEAD_LAYOUT,
            "{{#head}}<meta name=\"{{request.path}}\" content=\"x\">{{/head}}<h1>P</h1>",
            "E0501",
            "`<meta>`",
        ),
    ] {
        let src = app(page, &[("base.html", layout), ("p.html", tpl)]);
        let errs = errors(&src);
        assert!(
            errs.iter().any(|(c, m)| *c == code && m.contains(want)),
            "{tpl}: {errs:?}"
        );
    }
}

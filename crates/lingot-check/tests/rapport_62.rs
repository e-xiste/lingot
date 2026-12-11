//! Rapport du testeur n° 62 (11 décembre 2026), côté vérificateur.
//!
//! - M3 : un formulaire se juge avec ses champs, qu'ils soient écrits dans
//!   un gabarit inclus ou liés par `form="id"` (E0503, E0504, E0517, E0518,
//!   secret d'un mot de passe).
//! - M4 et m9 : la note sur une vue sans le prédicat des autres (majorité
//!   simple, sous-requêtes, prédicat creux ou appelé avec un littéral, vue
//!   gardée par sa règle, `unguarded` déclaré).
//! - m5 à m7 : classes de l'application (feuille liée, classe seulement
//!   citée, poids, collision avec une classe de Lingot).
//! - m8 : 32 `{{else if}}` à plat.

use lingot_check::{SourceSet, check};

const TOML: &str =
    "name = \"r62\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/r.redb\"\n[ui]\ntheme = \"aura\"\n";

const SOURCE: &str = "
table picks (id id primary key, name text not null, liked bool not null default false);
view picks() as select p.id, p.name, p.liked from picks p order by p.id limit 20 scan (picks);
policy picks: public;
action like(id id) as begin update picks set liked = true where id = :id; end;
policy like: public unscoped (picks);
action rename(id id, name text) as begin update picks set name = :name where id = :id; end;
policy rename: public unscoped (picks);
action seed(name text, note text = null) as begin insert into picks (name) values (:name); end;
policy seed: public;
page \"/login\" () load picks = picks() render \"x.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"en\"><head><title>t</title><link rel=\"stylesheet\" href=\"/static/app.css\"></head><body><h1>t</h1>{{> content}}</body></html>";

fn app_with(source: &str, page: &str, parts: &[(&str, &str)], css: &[(&str, &str)]) -> SourceSet {
    let mut templates = vec![
        ("base.html".to_string(), BASE.to_string()),
        ("x.html".to_string(), page.to_string()),
    ];
    templates.extend(parts.iter().map(|(n, t)| (n.to_string(), t.to_string())));
    SourceSet {
        toml: Some(TOML.into()),
        files: vec![("app.lingot".into(), source.into())],
        templates,
        statics: css
            .iter()
            .map(|(n, t)| (n.to_string(), t.as_bytes().to_vec()))
            .collect(),
        ..Default::default()
    }
}

fn app(page: &str, parts: &[(&str, &str)]) -> SourceSet {
    app_with(SOURCE, page, parts, &[("app.css", ".x { color: red; }")])
}

fn ok(src: &SourceSet) {
    let r = check(src);
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
}

fn refused(src: &SourceSet, code: &str, msg: &str) -> String {
    let r = check(src);
    let e = r
        .errors
        .iter()
        .find(|e| e.code == code && e.message.contains(msg))
        .unwrap_or_else(|| panic!("no {code} `{msg}`: {:#?}", r.errors));
    assert!(!e.fix.is_empty());
    e.fix.clone()
}

// --- M3 ---------------------------------------------------------------------

const TEXTS: &str = "data-form-offline=\"Offline.\" data-form-failed=\"Not sent.\" data-form-expired=\"Expired.\"";
const ZONE_OPEN: &str = "<ul lingot-live>{{#each picks.rows as p}}<li>";
const ZONE_CLOSE: &str = "</li>{{/each}}</ul>";
const FIELD: &str = "<input name=\"name\" ui=\"input\" aria-label=\"n\">";

#[test]
fn m3_a_field_of_a_partial_makes_its_form_a_form_to_fill_in_a_live_zone() {
    // Le formulaire dans la zone, son champ à remplir dans un gabarit inclus.
    let page = format!(
        "{ZONE_OPEN}<form ui=\"form\" lingot-action=\"rename\" {TEXTS}><input type=\"hidden\" name=\"id\" value=\"{{{{p.id}}}}\">{{{{> typed}}}}<button ui=\"button\">Go</button></form>{ZONE_CLOSE}"
    );
    let fix = refused(
        &app(&page, &[("_typed.html", FIELD)]),
        "E0517",
        "a `ui=\"form\"` inside a `lingot-live` zone has a field to fill",
    );
    assert!(fix.starts_with("put the form outside the zone"), "{fix}");
    // À travers deux inclusions.
    refused(
        &app(
            &page,
            &[("_typed.html", "<span>{{> deeper}}</span>"), ("_deeper.html", FIELD)],
        ),
        "E0517",
        "has a field to fill",
    );
    // Un `<select>`, une case, un champ sans `name` : des champs à remplir.
    for field in [
        "<select name=\"name\" ui=\"select\" aria-label=\"n\"><option>a</option></select>",
        "<textarea name=\"name\" ui=\"textarea\" aria-label=\"n\"></textarea>",
        "<input ui=\"input\" aria-label=\"n\">",
    ] {
        refused(&app(&page, &[("_typed.html", field)]), "E0517", "has a field to fill");
    }
    // Un champ caché ou un bouton dans le gabarit inclus : toujours un
    // bouton d'action, admis dans la zone.
    let like = format!(
        "{ZONE_OPEN}<form ui=\"form\" lingot-action=\"like\">{{{{> hidden}}}}<button ui=\"button\">Like</button></form>{ZONE_CLOSE}"
    );
    ok(&app(
        &like,
        &[("_hidden.html", "<input type=\"hidden\" name=\"id\" value=\"{{p.id}}\">")],
    ));
}

#[test]
fn m3_a_field_of_a_partial_makes_its_form_owe_its_texts() {
    let page =
        "<form ui=\"form\" lingot-action=\"seed\">{{> typed}}<button ui=\"button\">Go</button></form>".to_string();
    let fix = refused(
        &app(&page, &[("_typed.html", FIELD)]),
        "E0518",
        "a `<form ui=\"form\">` without `data-form-offline`",
    );
    assert!(fix.contains("data-form-offline=\""), "{fix}");
    // Avec ses textes : admis, et le paramètre exigé est trouvé dans le
    // gabarit inclus (E0504 le déclarait manquant).
    let page = format!(
        "<form ui=\"form\" lingot-action=\"seed\" {TEXTS}>{{{{> typed}}}}<button ui=\"button\">Go</button></form>"
    );
    ok(&app(&page, &[("_typed.html", FIELD)]));
}

#[test]
fn m3_the_fields_of_a_partial_are_checked_against_the_action() {
    let page = "<form lingot-action=\"seed\">{{> fields}}<button>Go</button></form>";
    // Un champ inconnu de l'action, écrit dans le gabarit inclus.
    let fix = refused(
        &app(page, &[("_fields.html", "<input name=\"name\"><input name=\"zz\">")]),
        "E0503",
        "field `zz` is not a parameter of action `seed`",
    );
    assert!(fix.contains("parameters of `seed`: name, note"), "{fix}");
    // Le paramètre exigé écrit dans le gabarit inclus est vu.
    ok(&app(
        page,
        &[("_fields.html", "<label>Name <input name=\"name\"></label>")],
    ));
    // Absent partout : E0504, comme avant.
    refused(
        &app(page, &[("_fields.html", "<input name=\"note\">")]),
        "E0504",
        "no field for required parameter `name`",
    );
    // Un champ fichier pour un paramètre qui n'en est pas un.
    refused(
        &app(
            page,
            &[(
                "_fields.html",
                "<input name=\"name\"><input type=\"file\" name=\"note\">",
            )],
        ),
        "E0507",
        "field `note` is a file input",
    );
    // Un champ écrit dans un formulaire du gabarit inclus reste le sien.
    ok(&app(
        "<form lingot-action=\"seed\"><input name=\"name\"><button>Go</button></form>{{> other}}",
        &[(
            "_other.html",
            "<form lingot-action=\"like\"><input type=\"hidden\" name=\"id\" value=\"1\"><button>Like</button></form>",
        )],
    ));
}

#[test]
fn m3_a_password_field_of_a_partial_is_secret() {
    // Le paramètre d'un champ `type="password"` est secret (jamais dans le
    // cookie du message, jamais au journal) : aussi quand le champ est
    // écrit dans un gabarit inclus.
    let direct = app(
        "<form lingot-action=\"rename\"><input type=\"hidden\" name=\"id\" value=\"1\"><input type=\"password\" name=\"name\" aria-label=\"n\"><button>Go</button></form>",
        &[],
    );
    let through = app(
        "<form lingot-action=\"rename\"><input type=\"hidden\" name=\"id\" value=\"1\">{{> secret}}<button>Go</button></form>",
        &[(
            "_secret.html",
            "<input type=\"password\" name=\"name\" aria-label=\"n\">",
        )],
    );
    let secrets = |src: &SourceSet| {
        let r = check(src);
        assert!(r.errors.is_empty(), "{:#?}", r.errors);
        let p = r.program.expect("a program");
        let a = p.actions.iter().find(|a| a.name == "rename").expect("rename");
        a.secrets.clone()
    };
    assert_eq!(secrets(&direct), vec![1]);
    assert_eq!(secrets(&through), vec![1]);
}

#[test]
fn m3_a_field_bound_by_the_form_attribute_belongs_to_that_form() {
    // Lié à un formulaire de la zone : un champ à remplir.
    let page = format!(
        "{ZONE_OPEN}<form id=\"f1\" ui=\"form\" lingot-action=\"rename\" {TEXTS}><input type=\"hidden\" name=\"id\" value=\"1\"><button ui=\"button\">Go</button></form>{ZONE_CLOSE}<input form=\"f1\" name=\"name\" ui=\"input\" aria-label=\"n\">"
    );
    refused(&app(&page, &[]), "E0517", "has a field to fill");
    // Hors zone : ses textes sont dus.
    let page = "<form id=\"f1\" ui=\"form\" lingot-action=\"seed\"><button ui=\"button\">Go</button></form><input form=\"f1\" name=\"name\" ui=\"input\" aria-label=\"n\">";
    refused(&app(page, &[]), "E0518", "without `data-form-offline`");
    // Avec ses textes : admis, le paramètre exigé est trouvé.
    let page = format!(
        "<form id=\"f1\" ui=\"form\" lingot-action=\"seed\" {TEXTS}><button ui=\"button\">Go</button></form><input form=\"f1\" name=\"name\" ui=\"input\" aria-label=\"n\">"
    );
    ok(&app(&page, &[]));
    // Un champ inconnu de l'action.
    let page = "<form id=\"f1\" lingot-action=\"seed\"><input name=\"name\"><button>Go</button></form><input form=\"f1\" name=\"zz\" aria-label=\"z\">";
    refused(
        &app(page, &[]),
        "E0503",
        "field `zz` is not a parameter of action `seed`",
    );
    // Écrit dans un formulaire, lié à un autre : c'est l'autre qui le reçoit.
    let page = "<form id=\"f1\" lingot-action=\"seed\"><button>Go</button></form><form lingot-action=\"like\"><input type=\"hidden\" name=\"id\" value=\"1\"><input form=\"f1\" name=\"name\" aria-label=\"n\"><button>Like</button></form>";
    ok(&app(page, &[]));
    // Un `id` que le gabarit ne porte pas, ou calculé : refusé.
    let fix = refused(
        &app(
            "<form lingot-action=\"seed\"><input name=\"name\"><button>Go</button></form><input form=\"nope\" name=\"note\" aria-label=\"n\">",
            &[],
        ),
        "E0507",
        "`form=\"nope\"` names no `<form id=\"nope\">` of this template",
    );
    assert!(fix.starts_with("write the field inside its `<form>`"), "{fix}");
    refused(
        &app(
            "<form id=\"f1\" lingot-action=\"seed\"><input name=\"name\"><button>Go</button></form><input form=\"{{p.id}}\" name=\"note\" aria-label=\"n\">",
            &[],
        ),
        "E0507",
        "the `form` attribute of a field must be literal",
    );
    // Un bouton sans `name` envoie un formulaire d'ailleurs : rien à juger.
    ok(&app(
        "<form id=\"f1\" lingot-action=\"seed\"><input name=\"name\"></form><button form=\"f1\">Go</button>",
        &[],
    ));
    // Un formulaire de recherche : hors du champ de la règle.
    ok(&app(
        "<form id=\"s\" method=\"get\" action=\"/login\"><button>Go</button></form><input form=\"s\" name=\"q\" aria-label=\"q\">",
        &[],
    ));
}

#[test]
fn m3_content_inside_a_form_is_refused() {
    let base = "<!doctype html><html lang=\"en\"><head><title>t</title></head><body><h1>t</h1><form lingot-action=\"seed\">{{> content}}<button>Go</button></form></body></html>";
    let mut src = app("<input name=\"name\">", &[]);
    src.templates[0].1 = base.to_string();
    let fix = refused(&src, "E0506", "`{{> content}}` inside a `lingot-action` form");
    assert!(fix.starts_with("close the form before `{{> content}}`"), "{fix}");
}

// --- M4, m9 -----------------------------------------------------------------

const POSTS: &str = "
table posts (id id primary key, author_id id not null default session.user_id references auth_user(id) on delete cascade, body text not null, private bool not null default false, tag text);
table follows (id id primary key, follower_id id not null references auth_user(id) on delete cascade, followee_id id not null references auth_user(id) on delete cascade, unique (follower_id, followee_id));
predicate can_see(author_id id, private bool) as
  :private = false or :author_id = session.user_id or exists (select 1 from follows f where f.followee_id = :author_id and f.follower_id = session.user_id);
predicate anything(id id) as :id > 0 or session.user_id is null;
view feed() as select p.id, p.body from posts p where can_see(p.author_id, p.private) order by p.id desc page 20 scan (posts);
policy feed: public;
view by_author(author_id id) as select p.id, p.body from posts p where p.author_id = :author_id and can_see(p.author_id, p.private) order by p.id desc page 20;
policy by_author: public;
";

const TRENDS: &str = "view trends() as select p.tag, count(*) as n from posts p where p.tag is not null group by p.tag order by p.tag limit 20 scan (posts);\npolicy trends: public;\n";
const SEARCH: &str = "view search(q text) as select p.id, p.body from posts p where contains(p.body, :q) order by p.id limit 20 scan (posts);\npolicy search: public;\n";

fn program(extra: &str) -> lingot_check::ir::Program {
    let src = SourceSet {
        toml: Some("name = \"r62\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/r.redb\"\n".into()),
        files: vec![("app.lingot".into(), format!("{POSTS}{extra}"))],
        ..Default::default()
    };
    let r = check(&src);
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    r.program.expect("a program")
}

/// (vue, prédicat) de chaque note.
fn notes(extra: &str) -> Vec<(String, String)> {
    program(extra)
        .unguarded
        .iter()
        .map(|u| (u.view.clone(), u.predicate.clone()))
        .collect()
}

fn note(view: &str, pred: &str) -> (String, String) {
    (view.to_string(), pred.to_string())
}

#[test]
fn m4_two_views_that_forget_the_predicate_are_both_named() {
    assert_eq!(notes(""), Vec::new());
    assert_eq!(notes(TRENDS), vec![note("trends", "can_see")]);
    // Deux contre deux : la majorité stricte faisait taire les deux notes.
    assert_eq!(
        notes(&format!("{TRENDS}{SEARCH}")),
        vec![note("trends", "can_see"), note("search", "can_see")]
    );
    // Deux gardées contre trois qui ne le sont pas.
    let third = "view ids() as select p.id from posts p order by p.id limit 20 scan (posts);\npolicy ids: public;\n";
    assert_eq!(notes(&format!("{TRENDS}{SEARCH}{third}")).len(), 3);
}

#[test]
fn m4_a_table_read_by_a_subquery_is_seen() {
    // Un compte par sous-requête scalaire.
    assert_eq!(
        notes(
            "view authors() as select u.id, (select count(*) from posts p where p.author_id = u.id) as n from auth_user u order by u.id limit 20 scan (auth_user);\npolicy authors: public;"
        ),
        vec![note("authors", "can_see")]
    );
    // Un `exists` dans le `where`.
    assert_eq!(
        notes(
            "view posters() as select u.id from auth_user u where exists (select 1 from posts p where p.author_id = u.id and p.private = true) order by u.id limit 20 scan (auth_user);\npolicy posters: public;"
        ),
        vec![note("posters", "can_see")]
    );
    // La sous-requête qui applique le prédicat : rien.
    assert_eq!(
        notes(
            "view authors() as select u.id, (select count(*) from posts p where p.author_id = u.id and can_see(p.author_id, p.private)) as n from auth_user u order by u.id limit 20 scan (auth_user);\npolicy authors: public;"
        ),
        Vec::new()
    );
    // La vue gardée dont une sous-requête relit la table sans le prédicat.
    assert_eq!(
        notes(
            "view with_count() as select p.id, (select count(*) from posts q where q.author_id = p.author_id) as n from posts p where can_see(p.author_id, p.private) order by p.id limit 20 scan (posts);\npolicy with_count: public;"
        ),
        vec![note("with_count", "can_see")]
    );
}

#[test]
fn m4_a_hollow_predicate_or_a_literal_argument_is_not_a_guard() {
    // Un autre prédicat, qu'aucune autre vue n'applique à la table.
    assert_eq!(
        notes(
            "view leak() as select p.id, p.body from posts p where anything(p.id) order by p.id limit 20 scan (posts);\npolicy leak: public;"
        ),
        vec![note("leak", "can_see")]
    );
    // Le même, appliqué par deux vues : un second prédicat de la table.
    assert_eq!(
        notes(
            "view a() as select p.id from posts p where anything(p.id) order by p.id limit 20 scan (posts);\npolicy a: public;\nview b() as select p.body from posts p where anything(p.id) order by p.id limit 20 scan (posts);\npolicy b: public;"
        ),
        Vec::new()
    );
    // Le prédicat appelé avec un littéral à la place de la colonne.
    assert_eq!(
        notes(
            "view leak() as select p.id, p.body from posts p where can_see(p.author_id, false) order by p.id limit 20 scan (posts);\npolicy leak: public;"
        ),
        vec![note("leak", "can_see(author_id, private)")]
    );
    // « 2 other views » : la vue notée ne se compte pas elle-même.
    let p = program(
        "view leak() as select p.id, p.body from posts p where can_see(p.author_id, false) order by p.id limit 20 scan (posts);\npolicy leak: public;",
    );
    assert_eq!(p.unguarded[0].by, 2);
    // Avec les colonnes d'usage, dans un autre ordre d'écriture du `where`.
    assert_eq!(
        notes(
            "view fine() as select p.id from posts p where p.tag is not null and can_see(p.author_id, p.private) order by p.id limit 20 scan (posts);\npolicy fine: public;"
        ),
        Vec::new()
    );
}

#[test]
fn m4_the_same_row_under_two_aliases_is_guarded_once() {
    // `q.id = p.id` : la même ligne ; la garde écrite sur `q` garde `p`.
    assert_eq!(
        notes(
            "view twin() as select p.id, p.body from posts p join posts q on q.id = p.id where can_see(q.author_id, q.private) order by p.id limit 20 scan (posts);\npolicy twin: public;"
        ),
        Vec::new()
    );
    // Une autre ligne de la table (`q.author_id = p.author_id`) : `p` n'est
    // pas gardée.
    assert_eq!(
        notes(
            "view other() as select p.id, p.body from posts p join posts q on q.author_id = p.author_id where can_see(q.author_id, q.private) order by p.id limit 20 scan (posts);\npolicy other: public;"
        ),
        vec![note("other", "can_see")]
    );
}

#[test]
fn m9_a_view_guarded_by_its_rule_gets_no_note() {
    // La règle appelle le prédicat sur les paramètres que le `where` égale
    // aux colonnes.
    assert_eq!(
        notes(
            "view one(post_id id, author_id id, private bool) returns one as select p.id, p.body from posts p where p.id = :post_id and p.author_id = :author_id and p.private = :private;\npolicy one: can_see(:author_id, :private);"
        ),
        Vec::new()
    );
    // La règle appelle le prédicat, mais le `where` ne lie pas ses
    // paramètres aux colonnes : la note reste.
    assert_eq!(
        notes(
            "view one(post_id id, author_id id, private bool) returns one as select p.id, p.body from posts p where p.id = :post_id;\npolicy one: can_see(:author_id, :private);"
        ),
        vec![note("one", "can_see")]
    );
    // Lié à moitié (`private` n'est pas égalé) : le prédicat ne reçoit pas
    // les colonnes d'usage.
    assert_eq!(
        notes(
            "view one(post_id id, author_id id, private bool) returns one as select p.id, p.body from posts p where p.id = :post_id and p.author_id = :author_id;\npolicy one: can_see(:author_id, :private);"
        ),
        vec![note("one", "can_see(author_id, private)")]
    );
    // Les vues que leur règle garde ne font pas d'un prédicat celui de la
    // table : aucune note pour les autres vues (faux positifs de `demo/`).
    let src = "
table bookings (id id primary key, client id not null references auth_user(id) on delete cascade, at timestamp not null);
predicate can_see_booking(id id) as exists (select 1 from bookings b where b.id = :id and b.client = session.user_id);
view booking(id id) returns one as select b.at from bookings b where b.id = :id;
policy booking: can_see_booking(:id);
view booking_page(id id) returns one as select b.id, b.at from bookings b where b.id = :id;
policy booking_page: can_see_booking(:id);
view planning() as select b.id, b.at from bookings b order by b.id limit 50 scan (bookings);
policy planning: authenticated;
";
    let r = check(&SourceSet {
        toml: Some("name = \"r62\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/r.redb\"\n".into()),
        files: vec![("app.lingot".into(), src.into())],
        ..Default::default()
    });
    assert!(r.errors.is_empty(), "{:#?}", r.errors);
    assert_eq!(r.program.expect("a program").unguarded, Vec::new());
}

#[test]
fn m4_a_view_declares_that_it_reads_a_table_on_purpose() {
    let declared = TRENDS.replace("policy trends: public;", "policy trends: public unguarded (posts);");
    // La note se tait pour elle, pas pour les autres.
    assert_eq!(notes(&declared), Vec::new());
    assert_eq!(notes(&format!("{declared}{SEARCH}")), vec![note("search", "can_see")]);
    // `lingot access` le rapporte : dans la règle, et en tête de revue.
    let p = program(&declared);
    let text = lingot_check::report::access_text(&p);
    assert!(text.contains("public unguarded (posts)"), "{text}");
    assert!(
        text.contains("views reading a table without that predicate on purpose (`unguarded`): trends (`posts`)"),
        "{text}"
    );
    let json = lingot_check::report::access_json(&p);
    assert!(json.contains("\"policy\":\"public unguarded (posts)\""), "{json}");
    // Avec une règle écrite, et après une autre déclaration.
    assert_eq!(
        notes(
            "view mine_all() as select p.id from posts p where p.tag = 'x' order by p.id limit 20 scan (posts);\npolicy mine_all: session.user_id is not null unguarded (posts);"
        ),
        Vec::new()
    );
    // La note dit comment déclarer.
    let u = &program(TRENDS).unguarded[0];
    assert!(
        lingot_check::report::unguarded_note(u).contains("`policy trends: <rule> unguarded (posts);`"),
        "{}",
        lingot_check::report::unguarded_note(u)
    );
}

fn refused_source(extra: &str, code: &str, msg: &str) -> String {
    let src = SourceSet {
        toml: Some("name = \"r62\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/r.redb\"\n".into()),
        files: vec![("app.lingot".into(), format!("{POSTS}{extra}"))],
        ..Default::default()
    };
    refused(&src, code, msg)
}

#[test]
fn m4_the_declaration_is_checked() {
    // Une table que la vue ne lit pas.
    let fix = refused_source(
        &TRENDS.replace("policy trends: public;", "policy trends: public unguarded (follows);"),
        "E0305",
        "`unguarded` names `follows`, but view `trends` does not read it",
    );
    assert!(fix.contains("view `trends` reads: posts"), "{fix}");
    // Une table nommée deux fois, une table inconnue.
    refused_source(
        &TRENDS.replace(
            "policy trends: public;",
            "policy trends: public unguarded (posts, posts);",
        ),
        "E0305",
        "`unguarded` names table `posts` twice",
    );
    let r = check(&SourceSet {
        toml: Some("name = \"r62\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/r.redb\"\n".into()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{POSTS}{}",
                TRENDS.replace("policy trends: public;", "policy trends: public unguarded (nope);")
            ),
        )],
        ..Default::default()
    });
    assert!(
        r.errors.iter().any(|e| e.message.contains("nope") && !e.fix.is_empty()),
        "{:#?}",
        r.errors
    );
    // Sur une action : la déclaration est celle d'une vue.
    let fix = refused_source(
        "action wipe() as begin delete from posts where author_id = session.user_id; end;\npolicy wipe: authenticated unguarded (posts);",
        "E0305",
        "`unguarded (...)` on the policy of an action",
    );
    assert!(fix.starts_with("remove `unguarded (...)`"), "{fix}");
    // Sans liste : la syntaxe est dite.
    let r = check(&SourceSet {
        toml: Some("name = \"r62\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/r.redb\"\n".into()),
        files: vec![(
            "app.lingot".into(),
            format!(
                "{POSTS}{}",
                TRENDS.replace("policy trends: public;", "policy trends: public unguarded;")
            ),
        )],
        ..Default::default()
    });
    assert!(
        r.errors.iter().any(|e| e.fix.contains("unguarded (table_a, table_b)")),
        "{:#?}",
        r.errors
    );
}

// --- m5 à m7 ----------------------------------------------------------------

fn styled(class: &str, css: &[(&str, &str)]) -> SourceSet {
    app_with(SOURCE, &format!("<p class=\"{class}\">x</p>"), &[], css)
}

#[test]
fn m5_a_class_only_cited_by_a_stylesheet_is_not_declared() {
    for css in [
        "a:not(.ghost) { color: red; }",
        "li:has(.ghost) { color: red; }",
        "a[href$=\".ghost\"] { color: red; }",
        "a[href$=.ghost] { color: red; }",
        "@supports selector(.ghost) { a { color: red; } }",
        ".ghost {}",
        ".ghost { }",
        ".ghost { color }",
        ".ghost { : red; }",
        "p::after { content: \".ghost { color: red }\"; }",
    ] {
        let r = check(&styled("ghost", &[("app.css", css)]));
        assert!(
            r.errors
                .iter()
                .any(|e| e.code == "E0519" && e.message.contains("ghost")),
            "{css}: {:#?}",
            r.errors
        );
    }
    // Ce qui déclare : une règle avec une déclaration, seule, dans une
    // règle `@`, enfermée dans une autre, ou à côté d'une classe citée.
    for css in [
        ".ghost { color: red }",
        ".ghost{--gap:1px}",
        "@media (min-width: 40rem) { .ghost { color: red; } }",
        ".card { .ghost { color: red; } }",
        ".ghost { .inner { color: red; } }",
        "p.ghost:not(.other) > a { color: red; }",
        "@layer app { @media print { .ghost { display: none; } } }",
    ] {
        ok(&styled("ghost", &[("app.css", css)]));
    }
}

#[test]
fn m5_a_class_wants_a_stylesheet_its_page_links() {
    // `base.html` lie `app.css`, pas `other.css`.
    let src = styled(
        "chart",
        &[
            ("app.css", ".x { color: red; }"),
            ("other.css", ".chart { color: red; }"),
        ],
    );
    let fix = refused(
        &src,
        "E0519",
        "class `chart` is declared by `static/other.css`, which page \"/login\" does not link",
    );
    assert!(
        fix.contains("<link rel=\"stylesheet\" href=\"/static/other.css\">") && fix.contains("templates/base.html"),
        "{fix}"
    );
    assert!(fix.contains("`static/app.css`"), "{fix}");
    // Déclarée par la feuille liée : admise.
    ok(&styled(
        "chart",
        &[
            ("app.css", ".chart { color: red; }"),
            ("other.css", ".chart { color: blue; }"),
        ],
    ));
}

#[test]
fn m6_the_stylesheets_of_the_application_are_weighed() {
    let small = ".chart { color: red; }";
    let p = check(&styled("chart", &[("app.css", small)]))
        .program
        .expect("a program");
    assert_eq!(p.app_css.sheets.len(), 1);
    assert_eq!(p.app_css.sheets[0].0, "app.css");
    assert_eq!(p.app_css.sheets[0].1, small.len());
    assert_eq!(
        p.app_css.heaviest_page.as_ref().map(|h| (h.0.as_str(), h.1)),
        Some(("/login", small.len()))
    );
    let text = lingot_check::report::access_text(&p);
    assert!(text.contains(&format!("static/app.css  {} B", small.len())), "{text}");
    assert!(lingot_check::report::access_json(&p).contains("\"kind\":\"stylesheet\",\"file\":\"static/app.css\""));
    // Une feuille lourde compte dans le budget de la page qui la lie.
    let mut big = String::from(small);
    for i in 0..12_000 {
        big.push_str(&format!(".c{i}{{color:red;margin:{i}px}}\n"));
    }
    let fix = refused(&styled("chart", &[("app.css", &big)]), "E0521", "page \"/login\" loads");
    assert!(
        fix.contains("`static/app.css`") && fix.contains("[ui] max_css_bytes = "),
        "{fix}"
    );
    // Le plafond se relève par déclaration.
    let mut src = styled("chart", &[("app.css", &big)]);
    src.toml = Some(format!("{TOML}max_css_bytes = 1000000\nmax_css_gzip_bytes = 1000000\n"));
    ok(&src);
}

#[test]
fn m7_a_stylesheet_that_redefines_a_class_of_lingot_is_noted() {
    let p = check(&styled(
        "chart flex",
        &[(
            "app.css",
            ".chart { color: red; } .flex { display: block; } .ui-button { color: red; }",
        )],
    ))
    .program
    .expect("a program");
    assert_eq!(p.app_css.notes.len(), 1, "{:#?}", p.app_css.notes);
    let note = &p.app_css.notes[0];
    assert!(
        note.starts_with("`static/app.css` redefines `.flex` (a utility Lingot also generates) and `.ui-button` (a class of the components)"),
        "{note}"
    );
    assert!(lingot_check::report::access_text(&p).contains(&format!("note: {note}")));
    // Rien pour une feuille qui ne déclare que ses classes.
    let p = check(&styled("chart", &[("app.css", ".chart { color: red; }")]))
        .program
        .expect("a program");
    assert_eq!(p.app_css.notes, Vec::<String>::new());
}

// --- m8 ---------------------------------------------------------------------

/// `{{#if}}` suivi de `n` `{{else if}}`, sur un entier de la vue.
fn chain(n: usize) -> String {
    let mut t = String::from("{{#each picks.rows as p}}<p>{{#if p.id == 0}}a");
    for i in 1..=n {
        t.push_str(&format!("{{{{else if p.id == {i}}}}}b"));
    }
    t.push_str("{{else}}z{{/if}}</p>{{/each}}");
    t
}

#[test]
fn m8_a_flat_chain_of_else_if_is_not_a_nesting() {
    // 31 branches passaient, 32 étaient refusées comme une imbrication.
    for n in [31, 32, 48, 64] {
        ok(&app(&chain(n), &[]));
    }
    // Au-delà, le message parle de la chaîne et la correction s'y applique.
    let fix = refused(&app(&chain(65), &[]), "E0106", "more than 64 `{{else if}}` branches");
    assert!(fix.contains("case when"), "{fix}");
    // L'imbrication garde sa borne et son message, chaînes comprises : 32
    // niveaux de blocs, chacun sous deux `{{else if}}`.
    let nested = |levels: usize| {
        let mut t = String::from("{{#each picks.rows as p}}");
        for _ in 1..levels {
            t.push_str("{{#if p.id == 0}}a{{else if p.id == 1}}b{{else if p.id == 2}}");
        }
        t.push('x');
        for _ in 1..levels {
            t.push_str("{{/if}}");
        }
        t.push_str("{{/each}}");
        format!("<p>{t}</p>")
    };
    ok(&app(&nested(21), &[]));
    refused(
        &app(&nested(40), &[]),
        "E0106",
        "blocks nested more than 32 levels deep",
    );
}

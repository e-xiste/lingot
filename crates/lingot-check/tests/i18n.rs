//! Traductions (8 décembre 2026) : `[i18n] languages`, catalogues
//! `messages/<code>.toml`, appels `{{t 'clé' nom=chemin}}`, liens de
//! langue, `<html lang>` et texte en dur. Chaque refus a son code (E0109,
//! E0227, E0228, E0515, E0516) et sa correction.

use lingot_check::i18n::Part;
use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"posts\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n";

const SOURCE: &str = "
enum mood ('calm', 'busy');
table posts (
  id id primary key,
  title text not null,
  likes int not null default 0,
  price decimal(2) not null default 0,
  at timestamp not null default now(),
  day date,
  pinned bool not null default false,
  mood mood not null default 'calm',
  tags text
);
view all_posts() as
  select p.id, p.title, p.likes, p.price, p.at, p.day, p.pinned, p.mood,
         array(select q.title from posts q where q.id = p.id order by q.title limit 5) as same
  from posts p order by p.id limit 50 scan (posts);
policy all_posts: public;
action add_post(title text) as begin insert into posts (title) values (:title); end;
policy add_post: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load posts = all_posts() render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a href=\"/_lingot/lang/fr?then={{request.path}}\">{{t 'lang.fr'}}</a><a href=\"/_lingot/lang/en?then={{request.path}}\">{{t 'lang.en'}}</a>{{> content}}</body></html>";
const LOGIN: &str = "<form lingot-action=\"auth_login\"><input name=\"email\" placeholder=\"{{t 'login.email'}}\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>";
const HOME: &str = "{{#each posts.rows as p}}<h2 title=\"{{t 'post.by' title=p.title}}\">{{p.title}}</h2><p>{{t 'post.likes' count=p.likes}} · {{t 'post.meta' price=p.price at=p.at day=p.day}} &middot; 42</p>{{else}}<p>{{t 'home.empty'}}</p>{{/each}}<form lingot-action=\"add_post\"><input name=\"title\"><button>{{t 'home.add'}}</button></form>";

const FR: &str = "# Catalogue français
app.name = \"Billets\"
lang.fr = \"Français\"
lang.en = \"English\"
login.email = \"Adresse e-mail\"
login.go = \"Se connecter\"
home.empty = \"Aucun billet.\"
home.add = \"Publier\"
post.by = \"Billet « {title} »\"
post.likes.one = \"{count} j'aime\"
post.likes.other = \"{count} j'aime\"
post.meta = \"{price} €, le {at} ({day})\"
";
const EN: &str = "app.name = \"Posts\"
lang.fr = \"Français\"
lang.en = \"English\"
login.email = \"E-mail address\"
login.go = \"Sign in\"
home.empty = \"No posts.\"
home.add = \"Publish\"
post.by = \"Post \\\"{title}\\\"\"
post.likes.one = \"{count} like\"
post.likes.other = \"{count} likes\"
post.meta = \"€{price}, {at} ({day})\"
";

struct App {
    toml: String,
    home: String,
    login: String,
    base: String,
    messages: Vec<(String, String)>,
}

impl App {
    fn new() -> App {
        App {
            toml: format!("{TOML}[i18n]\nlanguages = \"fr en\"\n"),
            home: HOME.into(),
            login: LOGIN.into(),
            base: BASE.into(),
            messages: vec![("en.toml".into(), EN.into()), ("fr.toml".into(), FR.into())],
        }
    }

    fn msg(mut self, file: &str, text: &str) -> App {
        match self.messages.iter_mut().find(|m| m.0 == file) {
            Some(m) => m.1 = text.into(),
            None => self.messages.push((file.into(), text.into())),
        }
        self
    }

    fn source(&self) -> SourceSet {
        SourceSet {
            toml: Some(self.toml.clone()),
            files: vec![("app.lingot".into(), SOURCE.into())],
            templates: vec![
                ("base.html".into(), self.base.clone()),
                ("home.html".into(), self.home.clone()),
                ("login.html".into(), self.login.clone()),
            ],
            messages: self.messages.clone(),
            ..Default::default()
        }
    }

    /// Les erreurs, chacune avec sa correction et sa position.
    fn errors(&self) -> Vec<lingot_syntax::Diagnostic> {
        let res = check(&self.source());
        for e in &res.errors {
            assert!(!e.fix.is_empty(), "error without fix: {e:?}");
            assert!(e.line > 0 && e.column > 0 && !e.file.is_empty(), "{e:?}");
        }
        assert_eq!(res.program.is_none(), !res.errors.is_empty());
        res.errors
    }
}

/// Une erreur de ce code qui dit `says`.
fn has(app: &App, code: &str, says: &str) {
    let errs = app.errors();
    assert!(
        errs.iter().any(|e| e.code == code && e.message.contains(says)),
        "no {code} saying `{says}` in {errs:#?}"
    );
}

/// Le seul code rendu, et le message qui doit le dire.
fn only(app: &App, code: &str, says: &str) -> lingot_syntax::Diagnostic {
    let errs = app.errors();
    assert!(
        errs.iter().all(|e| e.code == code) && !errs.is_empty(),
        "expected only {code}, got {errs:#?}"
    );
    assert!(
        errs.iter().any(|e| e.message.contains(says)),
        "no {code} saying `{says}` in {errs:#?}"
    );
    errs.into_iter().find(|e| e.message.contains(says)).unwrap()
}

#[test]
fn a_bilingual_application_compiles_to_split_messages() {
    let res = check(&App::new().source());
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    assert_eq!(p.config.languages, ["fr", "en"]);
    let i = p.i18n.as_ref().unwrap();
    assert_eq!(i.langs[0].code, "fr");
    let names: Vec<&str> = i.keys.iter().map(|k| k.name.as_str()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(names, sorted, "keys are sorted for a binary search");
    let likes = i.key("post.likes").unwrap();
    assert_eq!(i.keys[likes].params, ["count"]);
    assert_eq!(i.keys[likes].count, Some(0));
    // Formes `one` puis `other`, dans chaque langue.
    assert_eq!(i.langs[1].msgs[likes].len(), 2);
    assert_eq!(
        i.langs[1].msgs[likes][1],
        vec![Part::Arg(0), Part::Text(" likes".into())]
    );
    let meta = i.key("post.meta").unwrap();
    assert_eq!(i.keys[meta].params, ["at", "day", "price"]);
    assert_eq!(i.keys[meta].count, None);
    assert_eq!(
        i.langs[1].msgs[meta][0],
        vec![
            Part::Text("€".into()),
            Part::Arg(2),
            Part::Text(", ".into()),
            Part::Arg(0),
            Part::Text(" (".into()),
            Part::Arg(1),
            Part::Text(")".into()),
        ]
    );
    let by = i.key("post.by").unwrap();
    assert_eq!(i.langs[1].msgs[by][0][0], Part::Text("Post \"".into()));
}

#[test]
fn a_single_language_may_write_text_and_a_japanese_plural_has_one_form() {
    let mut app = App::new();
    app.toml = format!("{TOML}[i18n]\nlanguages = \"ja\"\n");
    app.messages.clear();
    let ja = FR
        .replace("post.likes.one = \"{count} j'aime\"\n", "")
        .replace("Billets", "投稿");
    app = app.msg("ja.toml", &ja);
    // Les liens nomment `fr` et `en`, non déclarées.
    let errs = app.errors();
    assert!(errs.iter().all(|e| e.code == "E0515"), "{errs:#?}");
    assert_eq!(errs.len(), 2);
    app.base = "<!doctype html><html lang=\"{{request.lang}}\"><body>Posts {{t 'app.name'}}{{t 'lang.fr'}}{{t 'lang.en'}}{{> content}}</body></html>".into();
    let res = check(&app.source());
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    let p = res.program.unwrap();
    let i = p.i18n.unwrap();
    assert_eq!(i.langs[0].msgs[i.key("post.likes").unwrap()].len(), 1);
}

#[test]
fn languages_are_checked_in_lingot_toml() {
    for (line, says) in [
        ("languages = \"fr xx\"", "`xx` is not a language"),
        ("languages = \"fr fr\"", "listed twice"),
        ("languages = \"fr  en\"", "separated by one space"),
        ("languages = \"\"", "separated by one space"),
        ("languages = fr", "separated by one space"),
        ("languages = \"en-GB\"", "`en-GB` is not a language"),
        ("default = \"fr\"", "unknown key"),
    ] {
        let mut app = App::new();
        app.toml = format!("{TOML}[i18n]\n{line}\n");
        let errs = app.errors();
        assert!(
            errs.iter().any(|e| e.code == "E0130" && e.message.contains(says)),
            "{line}: {errs:#?}"
        );
    }
}

#[test]
fn catalog_files_are_checked() {
    // Un catalogue d'une langue non déclarée.
    let e = only(
        &App::new().msg("de.toml", "app.name = \"x\"\n"),
        "E0109",
        "not the catalog",
    );
    assert_eq!(e.file, "messages/de.toml");
    assert!(e.fix.contains("add `de` to `languages`"), "{e:?}");
    only(&App::new().msg("fr.txt", "x"), "E0109", "not the catalog");
    only(&App::new().msg("old/", ""), "E0109", "not the catalog");
    // Une langue déclarée sans catalogue : dit dans `lingot.toml`.
    let mut app = App::new();
    app.messages.retain(|m| m.0 != "en.toml");
    let e = only(&app, "E0109", "has no catalog `messages/en.toml`");
    assert_eq!((e.file.as_str(), e.line), ("lingot.toml", 7));
    // Des catalogues sans `[i18n]` (ni appel, ni lien, ni `request.lang`).
    let mut app = App::new();
    app.toml = TOML.into();
    app.base = "<!doctype html><html lang=\"fr\"><body>{{> content}}</body></html>".into();
    app.home = "<p>x</p>".into();
    app.login = "<p>y</p>".into();
    let errs = app.errors();
    assert_eq!(errs.len(), 2, "{errs:#?}");
    assert!(
        errs.iter()
            .all(|e| e.code == "E0109" && e.message.contains("declares no language"))
    );
    // Une ligne fautive : sa position.
    let e = only(
        &App::new().msg("en.toml", &format!("{EN}home.bad = \"<em>x</em>\"\n")),
        "E0109",
        "HTML markup",
    );
    assert_eq!((e.file.as_str(), e.line), ("messages/en.toml", 12));
    // Les formes du pluriel de chaque langue.
    let e = only(
        &App::new().msg("en.toml", &EN.replace("post.likes.one = \"{count} like\"\n", "")),
        "E0109",
        "has the forms `other` in `en`",
    );
    assert!(e.fix.contains("`post.likes.one = \"...\"`"), "{e:?}");
    only(
        &App::new().msg("en.toml", &format!("{EN}post.likes.few = \"x\"\n")),
        "E0109",
        "plural form `few`",
    );
}

#[test]
fn catalogs_agree_with_each_other() {
    // Une clé absente d'une langue : dite dans le catalogue à qui elle
    // manque, la ligne de l'autre dans le message (changement délibéré du
    // 8 décembre 2026, rapport n° 43 ; voir docs/08-decisions.md).
    let e = only(
        &App::new().msg("en.toml", &EN.replace("home.add = \"Publish\"\n", "")),
        "E0228",
        "`home.add` is missing from `messages/en.toml`",
    );
    assert_eq!((e.file.as_str(), e.line), ("messages/en.toml", 1));
    assert!(e.message.contains("`messages/fr.toml`, line 8"), "{e:?}");
    assert!(e.fix.contains("`home.add = \"...\"`"), "{e:?}");
    // Des paramètres différents.
    let e = only(
        &App::new().msg(
            "en.toml",
            &EN.replace("€{price}, {at} ({day})", "€{cost}, {at} ({day})"),
        ),
        "E0228",
        "uses",
    );
    assert!(
        e.message.contains("`{cost}`") && e.message.contains("`{price}`"),
        "{e:?}"
    );
    // Un paramètre oublié dans une traduction compte aussi.
    only(
        &App::new().msg("en.toml", &EN.replace("€{price}, {at} ({day})", "€{price}, {at}")),
        "E0228",
        "uses",
    );
    // Au pluriel dans une langue, pas dans l'autre.
    only(
        &App::new().msg(
            "en.toml",
            &EN.replace(
                "post.likes.one = \"{count} like\"\npost.likes.other = \"{count} likes\"\n",
                "post.likes = \"{count} likes\"\n",
            ),
        ),
        "E0228",
        "plural",
    );
    // Une clé qu'aucun gabarit n'appelle.
    let e = only(
        &App::new()
            .msg("en.toml", &format!("{EN}home.old = \"Old\"\n"))
            .msg("fr.toml", &format!("{FR}home.old = \"Vieux\"\n")),
        "E0228",
        "`home.old` is used by no template",
    );
    // Dite dans le catalogue de la langue par défaut.
    assert_eq!(e.file, "messages/fr.toml");
}

#[test]
fn message_calls_are_checked_against_the_catalogs() {
    let home = |h: &str| {
        let mut app = App::new();
        app.home = format!("{HOME}{h}");
        app
    };
    let e = only(
        &home("<p>{{t 'home.emty'}}</p>"),
        "E0227",
        "unknown message `home.emty`",
    );
    assert!(e.fix.contains("`home.empty`"), "{e:?}");
    only(&home("<p>{{t 'nothing.here'}}</p>"), "E0227", "unknown message");
    let e = only(
        &home("{{#each posts.rows as p}}{{t 'post.likes.one'}}{{/each}}"),
        "E0227",
        "one form",
    );
    assert!(e.fix.contains("{{t 'post.likes' count=...}}"), "{e:?}");
    only(&home("{{t 'post.likes'}}"), "E0227", "without `count`");
    only(
        &home("{{#each posts.rows as p}}{{t 'post.meta' price=p.price at=p.at}}{{/each}}"),
        "E0227",
        "without its parameter `day`",
    );
    only(
        &home("{{#each posts.rows as p}}{{t 'home.empty' n=p.likes}}{{/each}}"),
        "E0227",
        "has no parameter `n`",
    );
    only(
        &home("{{#each posts.rows as p}}{{t 'post.likes' count=p.title}}{{/each}}"),
        "E0227",
        "not an `int`",
    );
    only(
        &home("{{#each posts.rows as p}}{{t 'post.likes' count=p.price}}{{/each}}"),
        "E0227",
        "not an `int`",
    );
    let e = only(
        &home("{{#each posts.rows as p}}{{t 'post.by' title=p.pinned}}{{/each}}"),
        "E0227",
        "cannot write",
    );
    assert!(e.fix.contains("{{#if"), "{e:?}");
    only(
        &home("{{#each posts.rows as p}}{{t 'post.by' title=p.mood}}{{/each}}"),
        "E0227",
        "cannot write",
    );
    only(
        &home("{{#each posts.rows as p}}{{t 'post.by' title=p.same}}{{/each}}"),
        "E0227",
        "is a list",
    );
    // Un chemin inconnu reste E0505.
    let errs = home("{{t 'post.by' title=nope.x}}").errors();
    assert!(errs.iter().all(|e| e.code == "E0505"), "{errs:#?}");
    // Jamais dans une URL.
    only(
        &home("<a href=\"/x?q={{t 'home.add'}}\">x</a>"),
        "E0227",
        "URL attribute",
    );
    // Syntaxe de l'appel : E0120.
    for bad in [
        "{{t \"home.add\"}}",
        "{{t home.add}}",
        "{{t 'home.add}}",
        "{{t 'home.add'x}}",
        "{{t 'post.likes' count}}",
        "{{t 'post.likes' count=3}}",
        "{{t 'post.likes' Count=p.likes}}",
        "{{t 'post.meta' at=p.at at=p.at}}",
    ] {
        let errs = home(bad).errors();
        assert!(errs.iter().any(|e| e.code == "E0120"), "{bad}: {errs:#?}");
    }
    // Sans `[i18n]`.
    let mut app = App::new();
    app.toml = TOML.into();
    app.messages.clear();
    app.base = "<!doctype html><html lang=\"fr\"><body>{{> content}}</body></html>".into();
    app.login = "<p>x</p>".into();
    let errs = app.errors();
    assert!(errs.iter().all(|e| e.code == "E0227"), "{errs:#?}");
    assert!(errs[0].message.contains("declares no language"), "{errs:#?}");
    assert!(errs[0].fix.contains("[i18n]"), "{errs:#?}");
}

#[test]
fn language_links_and_html_lang_are_checked() {
    let mut app = App::new();
    app.base = BASE.replace("/_lingot/lang/en?", "/_lingot/lang/de?");
    let e = only(&app, "E0515", "names `de`");
    assert!(e.fix.contains("`fr`, `en`"), "{e:?}");
    let mut app = App::new();
    app.base = BASE.replace("/_lingot/lang/en?then=", "/_lingot/lang/{{request.lang}}?then=");
    has(&app, "E0515", "is not `/_lingot/lang/<code>`");
    let mut app = App::new();
    app.base = BASE.replace("<html lang=\"{{request.lang}}\">", "<html lang=\"fr\">");
    only(&app, "E0515", "does not carry the language");
    let mut app = App::new();
    app.base = BASE.replace("<html lang=\"{{request.lang}}\">", "<html>");
    only(&app, "E0515", "does not carry the language");
    // Sans `[i18n]` : le lien ne compile pas, `request.lang` non plus.
    let mut app = App::new();
    app.toml = TOML.into();
    app.messages.clear();
    app.login = "<p>x</p>".into();
    app.home = "<a href=\"/_lingot/lang/en\">x</a>".into();
    app.base = "<!doctype html><html lang=\"{{request.lang}}\"><body>{{> content}}</body></html>".into();
    let errs = app.errors();
    assert!(errs.iter().any(|e| e.code == "E0515"), "{errs:#?}");
    assert!(
        errs.iter()
            .any(|e| e.code == "E0505" && e.message.contains("declares no language")),
        "{errs:#?}"
    );
}

#[test]
fn a_multilingual_template_writes_no_text() {
    let mut app = App::new();
    app.home = format!("{HOME}<p>Bonjour &amp; bienvenue</p>");
    let e = only(&app, "E0516", "`Bonjour &amp; bienvenue`");
    assert_eq!(e.file, "templates/home.html");
    assert!(
        e.fix.contains("messages/fr.toml") && e.fix.contains("{{t 'section.name'}}"),
        "{e:?}"
    );
    // Un attribut lu par une personne.
    let mut app = App::new();
    app.home = format!("{HOME}<img src=\"/x.png\" alt=\"Photo de {{{{request.path}}}}\">");
    only(&app, "E0516", "`Photo de`");
    let mut app = App::new();
    app.login = LOGIN.replace("placeholder=\"{{t 'login.email'}}\"", "placeholder=\"you@example.com\"");
    only(&app, "E0516", "you@example.com");
    // Ni chiffres, ni ponctuation, ni références, ni commentaires, ni
    // attributs de données ne sont du texte.
    // Rapport n° 62, M3 (changement délibéré) : `form="f"` doit nommer un
    // formulaire du gabarit ; l'essai en écrit un, de recherche.
    let mut app = App::new();
    app.home = format!(
        "{HOME}<p>42 · 3/4 — &nbsp;&#8594; @{{{{request.path}}}} →</p><!-- note --><form id=\"f\" method=\"get\" action=\"/\"></form><input name=\"x\" value=\"public\" class=\"wide\" form=\"f\"><option value=\"public\">"
    );
    let res = check(&app.source());
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
    // Les écritures japonaise et coréenne sont des lettres.
    let mut app = App::new();
    app.home = format!("{HOME}<p>投稿</p><p>게시물</p>");
    assert_eq!(app.errors().iter().filter(|e| e.code == "E0516").count(), 2);
}

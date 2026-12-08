//! Rapport n° 43 (8 décembre 2026, testeur sous-agent, traductions) :
//! interpolation dans les animations SVG et autres adresses SVG ou MathML
//! (sécurité), texte en dur qui échappait à E0516, diagnostics trompeurs
//! ou en cascade. Chaque test échoue sur 1370fee, sauf
//! `svg_and_mathml_addresses_follow_the_url_rules`, qui fixe un comportement
//! déjà juste.

use lingot_check::{SourceSet, check};

const TOML: &str = "name = \"posts\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n";

const SOURCE: &str = "
table posts (
  id id primary key,
  title text not null,
  likes int not null default 0
);
view all_posts() as
  select p.id, p.title, p.likes from posts p order by p.id limit 50 scan (posts);
policy all_posts: public;
action add_post(title text) as begin insert into posts (title) values (:title); end;
policy add_post: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load posts = all_posts() render \"home.html\" layout \"base.html\";
";

const BASE: &str = "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 'app.name'}}</title></head><body><a href=\"/_lingot/lang/fr?then={{request.path}}\">{{t 'lang.fr'}}</a><a href=\"/_lingot/lang/en?then={{request.target}}\">{{t 'lang.en'}}</a>{{> content}}</body></html>";
const LOGIN: &str = "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>";
const HOME: &str = "{{#each posts.rows as p}}<h2 title=\"{{t 'post.by' title=p.title}}\">{{p.title}}</h2><p>{{t 'post.likes' count=p.likes}}</p>{{else}}<p>{{t 'home.empty'}}</p>{{/each}}<form lingot-action=\"add_post\"><input name=\"title\"><button>{{t 'home.add'}}</button></form>";

const FR: &str = "app.name = \"Billets\"
lang.fr = \"Français\"
lang.en = \"English\"
login.go = \"Se connecter\"
home.empty = \"Aucun billet.\"
home.add = \"Publier\"
post.by = \"Billet « {title} »\"
post.likes.one = \"{count} j'aime\"
post.likes.other = \"{count} j'aime\"
";
const EN: &str = "app.name = \"Posts\"
lang.fr = \"Français\"
lang.en = \"English\"
login.go = \"Sign in\"
home.empty = \"No posts.\"
home.add = \"Publish\"
post.by = \"Post {title}\"
post.likes.one = \"{count} like\"
post.likes.other = \"{count} likes\"
";

struct App {
    toml: String,
    home: String,
    base: String,
    messages: Vec<(String, String)>,
    unreadable: Vec<(String, String)>,
}

impl App {
    fn new() -> App {
        App {
            toml: format!("{TOML}[i18n]\nlanguages = \"fr en\"\n"),
            home: HOME.into(),
            base: BASE.into(),
            messages: vec![("en.toml".into(), EN.into()), ("fr.toml".into(), FR.into())],
            unreadable: Vec::new(),
        }
    }

    /// Une application d'une seule langue, sans catalogue ni règle E0516 :
    /// pour juger les gabarits seuls.
    fn plain(home: &str) -> App {
        App {
            toml: TOML.into(),
            home: home.into(),
            base: "<!doctype html><html lang=\"fr\"><body>{{> content}}</body></html>".into(),
            messages: Vec::new(),
            unreadable: Vec::new(),
        }
    }

    fn home(h: &str) -> App {
        let mut app = App::new();
        app.home = format!("{HOME}{h}");
        app
    }

    fn msg(mut self, file: &str, text: &str) -> App {
        match self.messages.iter_mut().find(|m| m.0 == file) {
            Some(m) => m.1 = text.into(),
            None => self.messages.push((file.into(), text.into())),
        }
        self
    }

    fn source(&self) -> SourceSet {
        let login = if self.messages.is_empty() {
            "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>Go</button></form>".to_string()
        } else {
            LOGIN.to_string()
        };
        SourceSet {
            toml: Some(self.toml.clone()),
            files: vec![("app.lingot".into(), SOURCE.into())],
            templates: vec![
                ("base.html".into(), self.base.clone()),
                ("home.html".into(), self.home.clone()),
                ("login.html".into(), login),
            ],
            messages: self.messages.clone(),
            unreadable: self.unreadable.clone(),
            ..Default::default()
        }
    }

    fn errors(&self) -> Vec<lingot_syntax::Diagnostic> {
        let res = check(&self.source());
        for e in &res.errors {
            assert!(!e.fix.is_empty(), "error without fix: {e:?}");
            assert!(e.line > 0 && e.column > 0 && !e.file.is_empty(), "{e:?}");
        }
        res.errors
    }
}

/// Le seul code rendu, et le message qui doit le dire.
fn only(app: &App, code: &str, says: &str) -> lingot_syntax::Diagnostic {
    let errs = app.errors();
    assert!(
        errs.iter().all(|e| e.code == code) && !errs.is_empty(),
        "expected only {code}, got {errs:#?}"
    );
    let shown = format!("{errs:#?}");
    errs.into_iter()
        .find(|e| e.message.contains(says))
        .unwrap_or_else(|| panic!("no {code} saying `{says}` in {shown}"))
}

fn clean(app: &App) {
    let errs = app.errors();
    assert!(errs.is_empty(), "{errs:#?}");
}

// ---- 1. Adresses SVG et MathML (sécurité) ----

#[test]
fn svg_animations_take_no_interpolation() {
    let row = |inner: &str| {
        format!("{{{{#each posts.rows as p}}}}<svg><a href=\"/p\">{inner}<text>1</text></a></svg>{{{{/each}}}}")
    };
    for inner in [
        "<set attributeName=\"href\" to=\"{{p.title}}\"/>",
        "<set attributeName=\"href\" to=\"/{{p.title}}\"/>",
        "<animate attributeName=\"href\" values=\"{{p.title}}\"/>",
        "<animate attributeName=\"href\" from=\"{{p.title}}\" to=\"/x\"/>",
        "<animate attributeName=\"href\" by=\"{{p.title}}\"/>",
        "<animateMotion path=\"{{p.title}}\"/>",
        "<animateTransform attributeName=\"transform\" to=\"{{p.id}}\"/>",
        "<discard begin=\"{{p.id}}\"/>",
        "<ANIMATE attributeName=\"fill\" to=\"{{p.title}}\"/>",
        "<animate attributeName=\"{{p.title}}\" to=\"red\"/>",
    ] {
        let e = only(&App::plain(&row(inner)), "E0501", "");
        assert!(
            e.message.contains("SVG animation") || e.message.contains("animates"),
            "{inner}: {e:?}"
        );
    }
    // Un message n'y entre pas non plus.
    let e = only(
        &App::home(
            "<svg><a href=\"/p\"><set to=\"{{t 'home.add'}}\" attributeName=\"href\"/><set attributeName=\"fill\" to=\"{{t 'home.add'}}\"/><text>1</text></a></svg>",
        ),
        "E0501",
        "SVG animation",
    );
    assert!(e.fix.contains("keep its attributes literal"), "{e:?}");
}

#[test]
fn svg_animations_never_rewrite_an_address_or_a_handler() {
    for target in ["href", "xlink:href", "HREF", "onclick", "style", "target", "&#104;ref"] {
        let home = format!("<svg><a href=\"/p\"><set attributeName=\"{target}\" to=\"/x\"/><text>1</text></a></svg>");
        only(&App::plain(&home), "E0501", "animates an address");
    }
    // Une animation littérale d'un attribut de dessin reste permise.
    clean(&App::plain(
        "<svg><circle r=\"5\"><animate attributeName=\"r\" values=\"5;10;5\" dur=\"2s\" repeatCount=\"indefinite\"/><set attributeName=\"fill\" to=\"red\" begin=\"1s\"/></circle></svg>",
    ));
}

#[test]
fn svg_and_mathml_addresses_follow_the_url_rules() {
    let row = |inner: &str| format!("{{{{#each posts.rows as p}}}}{inner}{{{{/each}}}}");
    // Une donnée ne commence jamais une adresse (E0502), quel que soit
    // l'élément qui la porte.
    for inner in [
        "<svg><a href=\"{{p.title}}\"><text>1</text></a></svg>",
        "<svg><a xlink:href=\"{{p.title}}\"><text>1</text></a></svg>",
        "<svg><use href=\"{{p.title}}\"/></svg>",
        "<svg><use xlink:href=\"{{p.title}}\"/></svg>",
        "<svg><image href=\"{{p.title}}\"/></svg>",
        "<svg><filter id=\"f\"><feImage href=\"{{p.title}}\"/></filter></svg>",
        "<svg><text><textPath href=\"{{p.title}}\">1</textPath></text></svg>",
        "<math><mi href=\"{{p.title}}\">x</mi></math>",
        "<svg><a href=\"javascript:alert(1)\"><text>1</text></a></svg>",
        "<svg><use XLINK:HREF=\"data:image/svg+xml,x\"/></svg>",
    ] {
        only(&App::plain(&row(inner)), "E0502", "");
    }
    // Une adresse locale qui commence par un littéral est permise.
    clean(&App::plain(&row(
        "<svg><a href=\"/posts/{{p.id}}\"><text>1</text></a><use href=\"#icon\"/><image href=\"/p/{{p.id}}\"/></svg><math><mi href=\"/p/{{p.id}}\">x</mi></math>",
    )));
    // Un message jamais dans une adresse, SVG comprise.
    for inner in [
        "<svg><a href=\"/x?q={{t 'home.add'}}\"><text>1</text></a></svg>",
        "<svg><a xlink:href=\"/x?q={{t 'home.add'}}\"><text>1</text></a></svg>",
        "<svg><use href=\"/x#{{t 'home.add'}}\"/></svg>",
    ] {
        only(&App::home(inner), "E0227", "URL attribute");
    }
}

// ---- 3. Texte en dur (E0516) ----

#[test]
fn button_values_aria_texts_references_and_css_content_are_text() {
    for (home, says) in [
        (
            "<form lingot-action=\"add_post\"><input name=\"title\"><input type=\"submit\" value=\"Envoyer\"></form>",
            "Envoyer",
        ),
        (
            "<form lingot-action=\"add_post\"><input name=\"title\"><input value=\"Envoyer\" type=\"submit\"></form>",
            "Envoyer",
        ),
        ("<input type=\"BUTTON\" value=\"Ouvrir\">", "Ouvrir"),
        ("<input type=\"reset\" value=\"Effacer\">", "Effacer"),
        ("<input type=\"button\" value=\"&#69;\">", "&#69;"),
        ("<p aria-description=\"Liste des billets\">1</p>", "Liste des billets"),
        ("<p aria-roledescription=\"diapositive\">1</p>", "diapositive"),
        ("<p role=\"slider\" aria-valuetext=\"moyen\">1</p>", "moyen"),
        ("<p aria-placeholder=\"Rechercher\">1</p>", "Rechercher"),
        ("<p>&#69;&#110;&#118;&#111;&#121;&#101;&#114;</p>", "&#69;"),
        ("<p>&#x45;</p>", "&#x45;"),
        ("<p>&Eacute;&eacute;</p>", "&Eacute;"),
        ("<style>p::before { content: \"Bonjour\"; }</style>", "Bonjour"),
        ("<style>p::after{CONTENT:'Suite'}</style>", "Suite"),
    ] {
        only(&App::home(home), "E0516", says);
    }
    // Ce qui n'est pas du texte reste permis.
    clean(&App::home(
        "<input type=\"hidden\" name=\"x\" value=\"public\"><input type=\"submit\" value=\"→\"><p aria-hidden=\"true\" aria-valuenow=\"3\">&rarr; &nbsp; &#8594; &mdash; 42</p><style>.a { align-content: center; } .b::before { content: \"→ \"; } .c::after { content: attr(data-x); }</style>",
    ));
}

// ---- 4. Diagnostics ----

#[test]
fn a_direct_plural_form_gets_its_own_error() {
    let mut app = App::new();
    app.home = HOME.replace(
        "{{t 'post.likes' count=p.likes}}",
        "{{t 'post.likes.one' count=p.likes}}",
    );
    let e = only(&app, "E0227", "one form of the plural message `post.likes`");
    assert!(e.fix.contains("{{t 'post.likes' count=...}}"), "{e:?}");
}

#[test]
fn an_unused_message_fix_names_its_parameters_and_compiles() {
    let app = App::new()
        .msg(
            "fr.toml",
            &format!(
                "{FR}home.seen.one = \"{{count}} vue par {{who}}\"\nhome.seen.other = \"{{count}} vues par {{who}}\"\n"
            ),
        )
        .msg(
            "en.toml",
            &format!(
                "{EN}home.seen.one = \"{{count}} view by {{who}}\"\nhome.seen.other = \"{{count}} views by {{who}}\"\n"
            ),
        );
    let e = only(&app, "E0228", "`home.seen` is used by no template");
    assert!(e.fix.contains("{{t 'home.seen' count=... who=...}}"), "{e:?}");
    // La correction, chaque `...` remplacé par un chemin, compile.
    let mut fixed = app;
    fixed.home = format!(
        "{HOME}{{{{#each posts.rows as p}}}}<p>{{{{t 'home.seen' count=p.likes who=p.title}}}}</p>{{{{/each}}}}"
    );
    clean(&fixed);
}

#[test]
fn one_and_other_are_said_to_be_reserved() {
    let app = App::new()
        .msg("fr.toml", &format!("{FR}filter.other = \"Autre\"\n"))
        .msg("en.toml", &format!("{EN}filter.other = \"Other\"\n"));
    let e = only(&app, "E0109", "has the forms `other`");
    assert!(e.fix.contains("`one` and `other` are reserved"), "{e:?}");
}

#[test]
fn a_missing_message_is_reported_where_it_must_be_written() {
    let app = App::new().msg("en.toml", &EN.replace("home.add = \"Publish\"\n", ""));
    let e = only(&app, "E0228", "`home.add` is missing from `messages/en.toml`");
    // Dans le catalogue à qui elle manque, à la ligne de la clé qui la
    // précède dans l'ordre alphabétique (`app.name`, ligne 1).
    assert_eq!(e.file, "messages/en.toml");
    assert_eq!(e.line, 1);
    // Le texte à traduire et sa ligne.
    assert!(
        e.message.contains("`messages/fr.toml`, line 6") && e.message.contains("\"Publier\""),
        "{e:?}"
    );
    assert!(e.fix.contains("`home.add = \"...\"`"), "{e:?}");
}

#[test]
fn no_cascade_after_a_broken_configuration_or_catalog() {
    // `languages` invalide : l'erreur de `lingot.toml` seule.
    let mut app = App::new();
    app.toml = format!("{TOML}[i18n]\nlanguages = \"fr xx\"\n");
    let e = only(&app, "E0130", "`xx` is not a language");
    assert_eq!(e.file, "lingot.toml");
    // Un catalogue illisible : son E0107 seule.
    let mut app = App::new();
    app.messages.retain(|m| m.0 != "en.toml");
    app.unreadable
        .push(("messages/en.toml".into(), "not valid UTF-8".into()));
    only(&app, "E0107", "messages/en.toml");
    // Un lien (ou un dossier) à la place d'un catalogue : une seule erreur,
    // nommée sans barre finale.
    let mut app = App::new();
    app.messages.retain(|m| m.0 != "en.toml");
    app.messages.push(("en.toml/".into(), String::new()));
    let e = only(&app, "E0109", "a folder, a link or a special file");
    assert_eq!(e.file, "messages/en.toml");
    assert!(!e.message.contains("en.toml/"), "{e:?}");
}

#[test]
fn an_invalid_key_gets_a_valid_correction() {
    let e = only(
        &App::home("<p>{{t 'Home add'}}</p>"),
        "E0227",
        "`Home add` is not a message key",
    );
    assert!(e.fix.contains("{{t 'home_add'}}"), "{e:?}");
    let e = only(&App::home("<p>{{t '1.é-x..'}}</p>"), "E0227", "is not a message key");
    assert!(e.fix.contains("{{t 'k1.x'}}"), "{e:?}");
    // La clé proposée compile, une fois écrite dans les catalogues.
    let app = App::home("<p>{{t 'home_add'}}</p>")
        .msg("fr.toml", &format!("{FR}home_add = \"Ajouter\"\n"))
        .msg("en.toml", &format!("{EN}home_add = \"Add\"\n"));
    clean(&app);
}

#[test]
fn copied_source_lines_are_clipped() {
    let long = "x".repeat(500_000);
    let app = App::new().msg("en.toml", &format!("{EN}{long}\n"));
    let e = only(&app, "E0109", "cannot read line");
    assert!(e.message.len() < 300, "{} bytes", e.message.len());
    // Un fichier aux fins de ligne CR seules : une ligne, coupée.
    let cr = format!("{}\r", EN.replace('\n', "\r")).repeat(2000);
    let app = App::new().msg("en.toml", &cr);
    for e in app.errors() {
        assert!(e.message.len() < 400 && e.fix.len() < 600, "{e:?}");
    }
    // Dans un gabarit aussi.
    let e = only(
        &App::home(&format!("{{{{t 'a' {long}}}}}")),
        "E0120",
        "is not a parameter",
    );
    assert!(e.message.len() < 300, "{} bytes", e.message.len());
}

#[test]
fn request_target_is_a_template_path() {
    // `BASE` passe `{{request.target}}` au lien de langue.
    clean(&App::new());
}

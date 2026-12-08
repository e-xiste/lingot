//! Rapport n° 44 (8 décembre 2026, contre-essai des rapports n° 42 et 43,
//! binaire e90e70a) : texte en dur qui échappait encore à E0516 (B9),
//! interpolation dans les attributs SVG qui acceptent `url(...)` (B7),
//! contexte des messages dans `<textarea>`, `<option>` et `<title>` (B6).
//! Chaque test échoue sur e90e70a.

use lingot_check::{SourceSet, check};
use lingot_syntax::template::{EscCtx, TNode, parse_template};

const TOML: &str = "name = \"posts\"\n[auth]\nlogin_page = \"/login\"\n[data]\npath = \"data/p.redb\"\n";

const SOURCE: &str = "
table posts (id id primary key, title text not null);
view all_posts() as
  select p.id, p.title from posts p order by p.id limit 50 scan (posts);
policy all_posts: public;
page \"/login\" () render \"login.html\" layout \"base.html\";
page \"/\" () load posts = all_posts() render \"home.html\" layout \"base.html\";
";

const LOGIN: &str = "<form lingot-action=\"auth_login\"><input name=\"email\"><input type=\"password\" name=\"password\"><button>{{t 'login.go'}}</button></form>";
const FR: &str = "login.go = \"Se connecter\"\n";
const EN: &str = "login.go = \"Sign in\"\n";

/// Une application à deux langues : `base` et `home` donnés.
fn errors(base: &str, home: &str, languages: &str) -> Vec<lingot_syntax::Diagnostic> {
    let two = languages.contains(' ');
    let src = SourceSet {
        toml: Some(format!("{TOML}[i18n]\nlanguages = \"{languages}\"\n")),
        files: vec![("app.lingot".into(), SOURCE.into())],
        templates: vec![
            ("base.html".into(), base.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), LOGIN.into()),
        ],
        messages: if two {
            vec![("en.toml".into(), EN.into()), ("fr.toml".into(), FR.into())]
        } else {
            vec![("fr.toml".into(), FR.into())]
        },
        ..Default::default()
    };
    let res = check(&src);
    for e in &res.errors {
        assert!(!e.fix.is_empty(), "error without fix: {e:?}");
    }
    res.errors
}

const BASE: &str = "{{> content}}";

/// Les erreurs E0516 d'une page d'accueil, dans une application à deux
/// langues ; toute autre erreur fait échouer.
fn texts(base: &str, home: &str) -> Vec<String> {
    let errs = errors(base, home, "fr en");
    assert!(errs.iter().all(|e| e.code == "E0516"), "{errs:#?}");
    errs.into_iter().map(|e| e.message).collect()
}

#[test]
fn decimal_references_without_a_semicolon_are_letters() {
    for home in ["<p>&#66&#111&#110</p>", "<p>&#66</p>", "<p title=\"&#66&#111\">1</p>"] {
        assert_eq!(texts(BASE, home).len(), 1, "{home}");
    }
    // Ni symbole ni chiffre : rien (avant, `&#x2014` sans `;` était pris
    // pour une lettre à cause du `x`).
    assert!(texts(BASE, "<p>&#8212 &#x2014 &#8594; 42</p>").is_empty());
}

#[test]
fn css_strings_shown_to_people_are_text() {
    for home in [
        "<style>q { quotes: \"Bonjour\" \"Salut\"; }</style>",
        "<style>ul { list-style-type: \"Bonjour\"; }</style>",
        "<style>ul { list-style: \"Puce \" inside; }</style>",
        "<style>@counter-style x { system: cyclic; symbols: \"Un\" \"Deux\"; suffix: \" \"; }</style>",
        "<style>@counter-style y { system: numeric; symbols: \"0\" \"1\"; prefix: \"Chapitre \"; }</style>",
        "<style>p { text-overflow: \"suite\"; }</style>",
        "<style>p::before { content: \"\\42onjour\"; }</style>",
        "<style>p::before { content: \"\\42 \\6f n\"; }</style>",
        "<li style=\"list-style-type: 'Bonjour'\">1</li>",
    ] {
        assert_eq!(texts(BASE, home).len(), 1, "{home}");
    }
    // Ce qui ne se montre pas : nom de police, zones de grille, adresse,
    // sélecteur, commentaire, chaînes sans lettre.
    assert!(
        texts(
            BASE,
            "<style>/* content: \"Note\" */ body { font-family: \"Helvetica Neue\", sans-serif; grid-template-areas: \"header main\"; background: url(\"/static/fond.png\"); } input[type=\"text\"] { color: red; } q { quotes: \"«\" \"»\"; } li::before { content: \"→ \" counter(n) \". \"; }</style>"
        )
        .is_empty()
    );
}

#[test]
fn css_reads_through_attr_and_var_are_judged_across_templates() {
    // `content: attr(data-x)` : la valeur littérale de `data-x` est montrée,
    // même écrite dans un autre gabarit que la feuille de style.
    let base = "<style>td::before { content: attr(data-label) \": \"; }</style>{{> content}}";
    let found = texts(base, "<table><tr><td data-label=\"Titre\">1</td></tr></table>");
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("Titre"), "{found:?}");
    // Une propriété personnalisée, lue par `var()`, de proche en proche ;
    // déclarée dans `<style>` ou dans un attribut `style`.
    let base =
        "<style>:root { --x: \"Bonjour\"; --y: var(--x); } p::before { content: var(--y); }</style>{{> content}}";
    assert_eq!(texts(base, "<p>1</p>").len(), 1);
    let base = "<style>p::before { content: var(--note); }</style>{{> content}}";
    assert_eq!(texts(base, "<p style=\"--note: 'Bonjour'\">1</p>").len(), 1);
    // Sans lecture, ni l'attribut ni la propriété ne sont du texte : une
    // police dans une variable, un `data-*` lu par aucune feuille.
    let base = "<style>:root { --font: \"Helvetica Neue\"; } body { font-family: var(--font); } p::before { content: attr(data-n); }</style>{{> content}}";
    assert!(texts(base, "<p data-kind=\"Titre\" data-n=\"3\">1</p>").is_empty());
}

#[test]
fn abbr_and_text_field_values_are_text() {
    for home in [
        "<table><tr><th abbr=\"Titre\">1</th></tr></table>",
        "<input value=\"Bonjour\">",
        "<input type=\"text\" value=\"Bonjour\">",
        "<input type=\"search\" value=\"Bonjour\">",
    ] {
        assert_eq!(texts(BASE, home).len(), 1, "{home}");
    }
    // Une valeur envoyée par le formulaire (champ nommé) est une donnée par
    // défaut, comme celle d'un champ caché, d'une case, d'une adresse.
    assert!(
        texts(
            BASE,
            "<input name=\"label\" value=\"api\"><input type=\"text\" name=\"q\" value=\"recherche\"><input type=\"hidden\" name=\"k\" value=\"note\"><input type=\"email\" value=\"a@example.com\"><input type=\"checkbox\" value=\"on\"><input type=\"radio\" value=\"yes\"><input type=\"color\" value=\"#ffffff\">"
        )
        .is_empty()
    );
}

#[test]
fn svg_attributes_that_take_url_take_no_interpolation() {
    let row = |inner: &str| format!("{{{{#each posts.rows as p}}}}<svg>{inner}</svg>{{{{/each}}}}");
    for inner in [
        "<rect fill=\"url({{p.title}})\"/>",
        "<rect fill=\"{{p.title}}\"/>",
        "<rect stroke=\"url(#{{p.id}})\"/>",
        "<rect filter=\"url(/f/{{p.id}})\"/>",
        "<rect mask=\"url({{p.title}})\"/>",
        "<rect clip-path=\"url({{p.title}})\"/>",
        "<rect cursor=\"url({{p.title}}),auto\"/>",
        "<path marker-start=\"url({{p.title}})\"/>",
        "<path marker-mid=\"url({{p.title}})\"/>",
        "<path MARKER-END=\"url({{p.title}})\"/>",
    ] {
        let errs = errors(BASE, &row(inner), "fr");
        assert!(
            errs.len() == 1 && errs[0].code == "E0501" && errs[0].message.contains("presentation attribute"),
            "{inner}: {errs:#?}"
        );
        assert!(errs[0].fix.contains("keep the value literal"), "{:?}", errs[0]);
    }
    // Littéral, ou dans un autre attribut de dessin : permis.
    let errs = errors(
        BASE,
        &row("<rect fill=\"url(#shade)\" stroke=\"#336\" width=\"{{p.id}}\" opacity=\"0.5\"/>"),
        "fr",
    );
    assert!(errs.is_empty(), "{errs:#?}");
}

/// Le contexte de chaque message d'un gabarit, dans l'ordre.
fn msg_contexts(src: &str) -> Vec<EscCtx> {
    fn walk(nodes: &[TNode], out: &mut Vec<EscCtx>) {
        for n in nodes {
            match n {
                TNode::Msg { ctx, .. } => out.push(*ctx),
                TNode::If { then, els, .. } => {
                    walk(then, out);
                    walk(els, out);
                }
                TNode::Each { body, els, .. } => {
                    walk(body, out);
                    walk(els, out);
                }
                _ => {}
            }
        }
    }
    let (t, errs) = parse_template(0, "t.html", src);
    assert!(errs.is_empty(), "{errs:#?}");
    let mut out = Vec::new();
    walk(&t.nodes, &mut out);
    out
}

#[test]
fn messages_in_field_contents_are_not_isolated() {
    assert_eq!(
        msg_contexts(
            "<title>{{t 'a'}}</title><p>{{t 'a'}}</p><textarea name=\"x\">{{t 'a'}}</textarea><select><option>{{t 'a'}}<option value=\"2\">{{t 'a'}}</select><b>{{t 'a'}}</b><TEXTAREA>{{t 'a'}}</TEXTAREA><p>{{t 'a'}}</p>"
        ),
        [
            EscCtx::Field,
            EscCtx::Text,
            EscCtx::Field,
            EscCtx::Field,
            EscCtx::Field,
            EscCtx::Text,
            EscCtx::Field,
            EscCtx::Text
        ]
    );
}

//! Blocs de code coloré (9 décembre 2026, point 4 de la feuille de route des
//! sites publics) : `{{#code <langue>}} ... {{/code}}`, coloré à la
//! compilation, entièrement échappé, jamais un moyen d'écrire du HTML.

use lingot_check::{SourceSet, check};
use lingot_syntax::parse_template;
use lingot_syntax::template::TNode;

fn html(src: &str) -> String {
    let (t, errs) = parse_template(0, "p.html", src);
    assert!(errs.is_empty(), "{errs:?}");
    t.nodes
        .iter()
        .map(|n| match n {
            TNode::Text(s) => s.clone(),
            other => panic!("unexpected node {other:?}"),
        })
        .collect()
}

fn error(src: &str) -> (String, String, String) {
    let (_, errs) = parse_template(0, "p.html", src);
    let e = errs.first().unwrap_or_else(|| panic!("no error for {src}"));
    (e.code.to_string(), e.message.clone(), e.fix.clone())
}

#[test]
fn a_block_is_colored_and_escaped_at_compile_time() {
    let out =
        html("<h2>Vue</h2>\n{{#code lingot}}\nview v() as select n.id from notes n; -- <b>\n{{/code}}\n<p>Fin</p>");
    assert_eq!(
        out,
        "<h2>Vue</h2>\n<pre class=\"code\" data-lang=\"lingot\"><code><span class=\"t-k\">view</span> v() <span class=\"t-k\">as</span> <span class=\"t-k\">select</span> n.id <span class=\"t-k\">from</span> notes n; <span class=\"t-c\">-- &lt;b&gt;</span></code></pre>\n<p>Fin</p>"
    );
}

#[test]
fn the_content_is_raw_text_never_a_template() {
    // `{{...}}`, balises, commentaires, références : tout est montré tel quel.
    let out = html(
        "{{#code html}}<form lingot-action=\"x\">{{t 'a'}}{{{raw}}}<script>alert(1)</script><!-- c -->&amp;{{#if x}}</form>{{/code}}",
    );
    assert!(out.starts_with("<pre class=\"code\" data-lang=\"html\"><code>&lt;form "));
    assert!(out.contains("<span class=\"t-p\">{{t &#x27;a&#x27;}}</span>"));
    assert!(out.contains("&lt;script&gt;alert(1)&lt;/script&gt;&lt;!-- c --&gt;&amp;amp;"));
    assert!(!out.contains("<script") && !out.contains("<form") && !out.contains("<!--"));
    // Les seules balises produites : l'enveloppe et les `<span class="t-*">`.
    let tags: Vec<&str> = out
        .split('<')
        .skip(1)
        .map(|t| t.split(['>', ' ']).next().unwrap_or(""))
        .collect();
    assert!(
        tags.iter()
            .all(|t| matches!(*t, "pre" | "code" | "span" | "/span" | "/code" | "/pre")),
        "{tags:?}"
    );
}

#[test]
fn the_first_newline_and_the_closing_indent_are_not_code() {
    assert_eq!(
        html("<div>\n  {{#code sh}}\nlingot check app\n  {{/code}}\n</div>"),
        "<div>\n  <pre class=\"code\" data-lang=\"sh\"><code>lingot check app</code></pre>\n</div>"
    );
    assert_eq!(
        html("{{#code text}}a{{/code}}"),
        "<pre class=\"code\" data-lang=\"text\"><code>a</code></pre>"
    );
    // Une ligne vide au milieu reste.
    assert_eq!(
        html("{{#code toml}}\n[ui]\n\nx = 1\n{{/code}}"),
        "<pre class=\"code\" data-lang=\"toml\"><code><span class=\"t-k\">[ui]</span>\n\nx = 1</code></pre>"
    );
}

#[test]
fn a_block_can_show_a_whole_block() {
    // Les paires sont comptées : la documentation du bloc s'écrit en bloc.
    let out = html("{{#code html}}\n<div>{{#code sh}}ls{{/code}}</div>\n{{/code}}<p>x</p>");
    assert_eq!(
        out,
        "<pre class=\"code\" data-lang=\"html\"><code>&lt;div&gt;<span class=\"t-p\">{{#code sh}}</span>ls<span class=\"t-p\">{{/code}}</span>&lt;/div&gt;</code></pre><p>x</p>"
    );
}

#[test]
fn malformed_blocks_are_refused_with_a_fix() {
    let (code, msg, fix) = error("{{#code}}x{{/code}}");
    assert_eq!(code, "E0120");
    assert!(msg.contains("without a language"), "{msg}");
    assert!(fix.contains("{{#code lingot}}"), "{fix}");

    let (code, msg, fix) = error("{{#code lingo}}x{{/code}}");
    assert_eq!(code, "E0120");
    assert!(msg.contains("unknown language `lingo`"), "{msg}");
    assert!(
        fix.contains("did you mean `lingot`?") && fix.contains("`json`"),
        "{fix}"
    );

    let (code, msg, fix) = error("<div>{{#code sh}}ls</div>");
    assert_eq!(code, "E0120");
    assert!(msg.contains("never closed"), "{msg}");
    assert!(fix.contains("{{/code}}"), "{fix}");

    let (code, msg, _) = error("<p>a</p>{{/code}}");
    assert_eq!(code, "E0120");
    assert!(msg.contains("without `{{#code"), "{msg}");

    let (_, msg, fix) = error("{{#cod lingot}}x{{/cod}}");
    assert!(msg.contains("unknown block"), "{msg}");
    assert!(fix.contains("{{#code <language>}}"), "{fix}");
}

#[test]
fn a_block_goes_where_a_pre_goes() {
    for (src, what) in [
        ("<p>Run {{#code sh}}ls{{/code}}</p>", "holds only text"),
        ("<a href=\"/\">{{#code sh}}ls{{/code}}</a>", "holds only text"),
        ("<pre><code>{{#code sh}}ls{{/code}}</code></pre>", "holds only text"),
        ("<h2>{{#code sh}}ls{{/code}}</h2>", "holds only text"),
        (
            "<textarea name=\"x\">{{#code sh}}ls{{/code}}</textarea>",
            "`<textarea>`",
        ),
        ("<html><head>{{#code sh}}ls{{/code}}</head></html>", "`<head>`"),
    ] {
        let (code, msg, fix) = error(src);
        assert_eq!(code, "E0120", "{src}");
        assert!(msg.contains(what), "{src}: {msg}");
        assert!(fix.contains("<code>lingot check</code>"), "{fix}");
    }
    // Après la fermeture de l'élément, et dans un bloc ou une liste : admis.
    html("<p>Run:</p>{{#code sh}}ls{{/code}}<details><summary>Voir</summary>{{#code sh}}ls{{/code}}</details>");
    let (t, errs) = parse_template(
        0,
        "p.html",
        "{{#each xs.rows as x}}<li>{{#code sh}}ls{{/code}}</li>{{/each}}",
    );
    assert!(errs.is_empty(), "{errs:?}");
    assert_eq!(t.code.len(), 1);
}

#[test]
fn an_oversized_block_is_refused() {
    let big = format!("{{{{#code text}}}}{}{{{{/code}}}}", "x".repeat(70_000));
    let (code, msg, _) = error(&big);
    assert_eq!(code, "E0106");
    assert!(msg.contains("more than 65536"), "{msg}");
}

fn app(toml_extra: &str, page: &str, messages: &[(&str, &str)]) -> SourceSet {
    let multi = !messages.is_empty();
    let base = if multi {
        "<!doctype html><html lang=\"{{request.lang}}\"><head><title>{{t 't'}}</title></head><body>{{> content}}</body></html>"
    } else {
        "<!doctype html><html lang=\"fr\"><head><title>T</title></head><body>{{> content}}</body></html>"
    };
    SourceSet {
        toml: Some(format!(
            "name = \"c\"\n[auth]\nlogin_page = \"/\"\n[data]\npath = \"data/c.redb\"\n{toml_extra}"
        )),
        files: vec![(
            "app.lingot".into(),
            "page \"/\" () render \"p.html\" layout \"base.html\";\n".into(),
        )],
        templates: vec![("base.html".into(), base.into()), ("p.html".into(), page.into())],
        messages: messages.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(),
        ..Default::default()
    }
}

#[test]
fn code_is_not_text_to_translate() {
    // Deux langues : un texte écrit est refusé (E0516), un bloc de code non.
    let msgs = [
        ("fr.toml", "t = \"Titre\"\nh = \"Bonjour\"\n"),
        ("en.toml", "t = \"Title\"\nh = \"Hello\"\n"),
    ];
    let ok = app(
        "[i18n]\nlanguages = \"fr en\"\n",
        "<h1>{{t 'h'}}</h1>{{#code lingot}}-- Une vue publique\nview v() as select 1;{{/code}}",
        &msgs,
    );
    let res = check(&ok);
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let bad = app(
        "[i18n]\nlanguages = \"fr en\"\n",
        "<h1>{{t 'h'}}</h1><p>Une vue</p>",
        &msgs,
    );
    assert!(check(&bad).errors.iter().any(|e| e.code == "E0516"));
}

#[test]
fn a_ui_application_receives_the_style_of_its_code_blocks() {
    let with = app("[ui]\n", "<h1>Code</h1>{{#code json}}{\"a\": 1}{{/code}}", &[]);
    let res = check(&with);
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    let css = String::from_utf8(res.program.unwrap().stylesheet.unwrap().css).unwrap();
    assert!(css.contains(".code{") || css.contains(".code {"), "no .code rule");
    assert!(css.contains(".t-p"), "no token rule");
    let without = app("[ui]\n", "<h1>Code</h1><p>Rien</p>", &[]);
    let css = String::from_utf8(check(&without).program.unwrap().stylesheet.unwrap().css).unwrap();
    assert!(!css.contains(".t-p"), "code rules without a code block");
}

fn with_source(source: &str) -> SourceSet {
    let mut s = app("", "<h1>Docs</h1>", &[]);
    s.files = vec![("app.lingot".into(), source.into())];
    s
}

#[test]
fn a_page_path_may_end_with_a_slash_and_nothing_else_may() {
    // Barre finale (9 décembre 2026) : la forme des adresses d'un hébergeur
    // statique, pour une page seulement.
    let ok = with_source(
        "page \"/\" () render \"p.html\" layout \"base.html\";\npage \"/docs/\" () render \"p.html\" layout \"base.html\";\npage \"/docs/{id}/\" (id int) render \"p.html\" layout \"base.html\";\n",
    );
    let res = check(&ok);
    assert!(res.errors.is_empty(), "{:?}", res.errors);
    for (src, code) in [
        (
            "page \"/docs//x\" () render \"p.html\" layout \"base.html\";\n",
            "E0508",
        ),
        ("page \"//\" () render \"p.html\" layout \"base.html\";\n", "E0508"),
        (
            "view v() as select 1 as n;\npolicy v: public;\nexpose view v as get \"/api/v/\";\n",
            "E0601",
        ),
    ] {
        let res = check(&with_source(&format!(
            "page \"/\" () render \"p.html\" layout \"base.html\";\n{src}"
        )));
        assert!(res.errors.iter().any(|e| e.code == code), "{src}: {:?}", res.errors);
    }
}

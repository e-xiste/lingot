//! Gabarits rédigés par langue (rapport n° 52, B6).
//!
//! Dans une application à deux langues ou plus, `templates/docs.fr.html`
//! et `templates/docs.en.html` sont les deux versions de `docs.html` : une
//! page, une mise en page, une inclusion ou `404.html` les nomme toutes par
//! `docs.html`, et Lingot rend celle de `request.lang`. Le texte y est écrit
//! en dur (E0516 ne les lit pas : la langue est connue). Lingot vérifie
//! qu'il y a une version par langue déclarée, et que les versions ont la
//! même structure : mêmes liens vers le site, mêmes formulaires, mêmes
//! valeurs lues, mêmes inclusions, même `{{#head}}`. Seuls le texte, les
//! ancres (une ancre se traduit avec son titre) et les liens de langue
//! (`/_lingot/lang/<code>`) changent.
//!
//! Les versions deviennent un seul gabarit : une suite de
//! `{{#if request.lang == '<code>'}}`, avant, dans et après le `{{#head}}`,
//! qui reste au premier niveau. Le reste de la vérification et le rendu
//! n'en savent rien.

use lingot_syntax::diag::{Diagnostic, Span};
use lingot_syntax::template::{TExpr, TNode, Template};
use std::collections::{BTreeSet, HashMap};

/// Regroupe les versions par langue de `templates` (nom, gabarit, fichier).
/// `files` nomme les fichiers des erreurs.
pub fn merge(
    templates: &mut HashMap<String, (Template, u32)>,
    langs: &[String],
    files: &[String],
    errs: &mut Vec<Diagnostic>,
) {
    if langs.len() < 2 {
        return;
    }
    // `docs.fr.html` -> (`docs.html`, rang de `fr`).
    let mut groups: HashMap<String, Vec<(usize, String)>> = HashMap::new();
    for name in templates.keys() {
        let Some(stem) = name.strip_suffix(".html") else {
            continue;
        };
        let Some((base, code)) = stem.rsplit_once('.') else {
            continue;
        };
        if let Some(i) = langs.iter().position(|l| l == code) {
            groups
                .entry(format!("{base}.html"))
                .or_default()
                .push((i, name.clone()));
        }
    }
    let mut bases: Vec<String> = groups.keys().cloned().collect();
    bases.sort();
    for base in bases {
        let mut found = groups.remove(&base).unwrap_or_default();
        found.sort();
        let first_file = templates.get(&found[0].1).map_or(0, |t| t.1);
        let file_name = |f: u32| files.get(f as usize).cloned().unwrap_or_default();
        let at = Span::new(first_file, 1, 1);
        if templates.contains_key(&base) {
            errs.push(Diagnostic::new(
                "E0506",
                &file_name(first_file),
                at,
                format!(
                    "templates `{base}` and `{}` both exist: one page has either one template for every language, or one per language",
                    found[0].1
                ),
                format!(
                    "keep `{base}` (its text in the catalogs, `{{{{t 'key'}}}}`), or remove it and write one template per language: {}",
                    langs.iter().map(|l| format!("`{}`", variant_name(&base, l))).collect::<Vec<_>>().join(", ")
                ),
            ));
            continue;
        }
        let missing: Vec<String> = langs
            .iter()
            .enumerate()
            .filter(|(i, _)| !found.iter().any(|f| f.0 == *i))
            .map(|(_, l)| variant_name(&base, l))
            .collect();
        if !missing.is_empty() {
            errs.push(Diagnostic::new(
                "E0506",
                &file_name(first_file),
                at,
                format!(
                    "`{}` has no version for every language: `templates/{}` is missing",
                    found[0].1,
                    missing.join("`, `templates/")
                ),
                format!(
                    "write one template per declared language ({}), with the same links, forms and values; only the text changes",
                    langs.join(", ")
                ),
            ));
            continue;
        }
        let variants: Vec<(String, Template, u32)> = found
            .iter()
            .filter_map(|(_, n)| templates.remove(n).map(|(t, f)| (n.clone(), t, f)))
            .collect();
        if variants.iter().any(|v| v.1.broken) {
            // Leurs erreurs suffisent ; le gabarit reste absent et ses
            // pages ne se compilent pas une seconde fois.
            let mut t = variants[0].1.clone();
            t.broken = true;
            templates.insert(base, (t, variants[0].2));
            continue;
        }
        let shapes: Vec<BTreeSet<String>> = variants.iter().map(|v| shape(&v.1)).collect();
        let mut same = true;
        for (k, s) in shapes.iter().enumerate().skip(1) {
            if *s == shapes[0] {
                continue;
            }
            same = false;
            let only = |a: &BTreeSet<String>, b: &BTreeSet<String>| {
                a.difference(b).take(4).cloned().collect::<Vec<_>>().join("; ")
            };
            let (here, there) = (only(s, &shapes[0]), only(&shapes[0], s));
            errs.push(Diagnostic::new(
                "E0506",
                &file_name(variants[k].2),
                Span::new(variants[k].2, 1, 1),
                format!(
                    "`{}` and `{}` differ by more than their text: {}{}",
                    variants[k].0,
                    variants[0].0,
                    if here.is_empty() {
                        String::new()
                    } else {
                        format!("only in `{}`: {here}", variants[k].0)
                    },
                    if there.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "{}only in `{}`: {there}",
                            if here.is_empty() { "" } else { "; " },
                            variants[0].0
                        )
                    },
                ),
                "the versions of a template in each language have the same links to the site, forms, values (`{{x}}`, `{{#each}}`), inclusions and `{{#head}}`: write the same ones in each, and translate only the text",
            ));
        }
        if !same {
            continue;
        }
        let file = variants[0].2;
        templates.insert(base, (join(variants, langs), file));
    }
}

fn variant_name(base: &str, lang: &str) -> String {
    format!("{}.{lang}.html", base.strip_suffix(".html").unwrap_or(base))
}

/// Ce qui ne change pas d'une langue à l'autre.
fn shape(t: &Template) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut flat = String::new();
    walk(t, &t.nodes, &mut out, &mut flat);
    // Les adresses locales des liens et des formulaires, sans requête ni
    // ancre (une ancre se traduit).
    for attr in [" href=\"", " action=\"", " formaction=\"", " src=\""] {
        let mut rest = flat.as_str();
        while let Some(i) = rest.find(attr) {
            rest = &rest[i + attr.len()..];
            let value = rest.split('"').next().unwrap_or("");
            // Un lien de langue (`/_lingot/lang/fr`) nomme l'autre langue.
            if value.starts_with('/') && !value.starts_with("//") && !value.starts_with("/_lingot/lang/") {
                let path = value.split(['?', '#']).next().unwrap_or("");
                out.insert(format!("link `{}`", path.replace('\u{1}', "{{…}}")));
            }
        }
    }
    out
}

fn walk(t: &Template, nodes: &[TNode], out: &mut BTreeSet<String>, flat: &mut String) {
    for n in nodes {
        match n {
            TNode::Text(s) => flat.push_str(s),
            TNode::LangPrefix { .. } => {}
            TNode::Out { path, .. } => {
                flat.push('\u{1}');
                out.insert(format!("value `{{{{{}}}}}`", path.join(".")));
            }
            TNode::Msg { args, .. } => {
                flat.push('\u{1}');
                for (_, p) in args {
                    out.insert(format!("value `{{{{{}}}}}`", p.join(".")));
                }
            }
            TNode::If { then, els, .. } | TNode::ListIf { then, els, .. } => {
                walk(t, then, out, flat);
                walk(t, els, out, flat);
            }
            TNode::Each { list, body, els, .. } => {
                out.insert(format!("list `{{{{#each {}}}}}`", list.join(".")));
                walk(t, body, out, flat);
                walk(t, els, out, flat);
            }
            TNode::Include { name, .. } => {
                out.insert(format!("inclusion `{{{{> {name}}}}}`"));
            }
            TNode::Form { form, attrs, .. } => {
                if let Some(f) = t.forms.get(*form) {
                    out.insert(format!("form `lingot-action=\"{}\"`", f.action));
                }
                walk(t, attrs, out, flat);
            }
            TNode::Head { body, .. } => {
                out.insert("block `{{#head}}`".into());
                walk(t, body, out, flat);
            }
            _ => flat.push('\u{1}'),
        }
    }
}

/// Décale les rangs de formulaire et de liste d'une version jointe aux
/// autres.
fn shift(nodes: &mut [TNode], forms: usize, lists: usize) {
    for n in nodes {
        match n {
            TNode::Form { form, attrs, then } => {
                *form += forms;
                shift(attrs, forms, lists);
                if let Some(then) = then {
                    shift(then, forms, lists);
                }
            }
            TNode::ListIf { list, then, els, .. } => {
                *list += lists;
                shift(then, forms, lists);
                shift(els, forms, lists);
            }
            TNode::ListHref { list, .. } => *list += lists,
            TNode::If { then, els, .. } => {
                shift(then, forms, lists);
                shift(els, forms, lists);
            }
            TNode::Each { body, els, .. } => {
                shift(body, forms, lists);
                shift(els, forms, lists);
            }
            TNode::Head { body, .. } => shift(body, forms, lists),
            _ => {}
        }
    }
}

/// `{{#if request.lang == 'a'}}…{{else}}{{#if request.lang == 'b'}}…{{else}}…`
/// : la dernière version en dernier recours.
fn chain(parts: Vec<Vec<TNode>>, langs: &[String], span: Span) -> Vec<TNode> {
    if parts.iter().all(Vec::is_empty) {
        return Vec::new();
    }
    let mut parts = parts;
    let mut out = parts.pop().unwrap_or_default();
    for (i, then) in parts.into_iter().enumerate().rev() {
        out = vec![TNode::If {
            cond: TExpr::Eq(
                Box::new(TExpr::Path(vec!["request".into(), "lang".into()], span)),
                Box::new(TExpr::Str(langs[i].clone())),
            ),
            then,
            els: out,
            span,
            failed_form: false,
        }];
    }
    out
}

/// Un seul gabarit fait des versions (dans l'ordre des langues).
fn join(variants: Vec<(String, Template, u32)>, langs: &[String]) -> Template {
    let span = Span::new(variants[0].2, 1, 1);
    let mut merged = Template::default();
    let (mut before, mut heads, mut after) = (Vec::new(), Vec::new(), Vec::new());
    let mut head_span = None;
    for (_, mut t, _) in variants {
        let (forms, lists) = (merged.forms.len(), merged.lists.len());
        shift(&mut t.nodes, forms, lists);
        let at = t.nodes.iter().position(|n| matches!(n, TNode::Head { .. }));
        let mut nodes = std::mem::take(&mut t.nodes);
        match at {
            Some(k) => {
                let rest = nodes.split_off(k + 1);
                if let Some(TNode::Head { body, span }) = nodes.pop() {
                    head_span.get_or_insert(span);
                    heads.push(body);
                }
                before.push(nodes);
                after.push(rest);
            }
            None => {
                before.push(nodes);
                after.push(Vec::new());
            }
        }
        merged.forms.extend(t.forms);
        merged.statics.extend(t.statics);
        merged.images.extend(t.images);
        merged.oidc.extend(t.oidc);
        merged.messages.extend(t.messages);
        merged.langs.extend(t.langs);
        merged.themes.extend(t.themes);
        merged.html.extend(t.html);
        // Le texte d'une version est dans sa langue : pas de E0516.
        merged.css_reads.extend(t.css_reads);
        merged.css_links.extend(t.css_links);
        merged.live = merged.live.or(t.live);
        merged.live_includes.extend(t.live_includes);
        merged.ui.extend(t.ui);
        merged.classes.extend(t.classes);
        merged.dynamic_classes.extend(t.dynamic_classes);
        // Un titre et un `<h1>` dans chaque version (E0520).
        let first = before.len() == 1;
        merged.seo.title = t.seo.title && (first || merged.seo.title);
        merged.seo.h1 = t.seo.h1 && (first || merged.seo.h1);
        merged.seo.head_end |= t.seo.head_end;
        merged.seo.html.extend(t.seo.html);
        merged.seo.images.extend(t.seo.images);
        merged.ids.extend(t.ids);
        merged.targets.extend(t.targets);
        merged.filters.extend(t.filters);
        merged.styles.extend(t.styles);
        merged.lists.extend(t.lists);
        merged.code.extend(t.code);
        merged.head_outside = merged.head_outside.or(t.head_outside);
    }
    let mut nodes = chain(before, langs, span);
    if let Some(hs) = head_span {
        nodes.push(TNode::Head {
            body: chain(heads, langs, span),
            span: hs,
        });
    }
    nodes.extend(chain(after, langs, span));
    merged.nodes = nodes;
    merged
}

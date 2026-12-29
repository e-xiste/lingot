//! Issue #16 : la documentation MCP servie en anglais (`lingot mcp --lang
//! en`). Chaque traduction tient le plafond de la ressource française, garde
//! les mêmes URI, et ses blocs de code sont ceux du français à l'octet près,
//! commentaires mis à part : une traduction ne perd ni ne change une
//! précision de code.

use lingot_mcp::resources::{self, Lang};
use lingot_mcp::{Server, resources::cap};

/// Les blocs de code d'un texte Markdown : (langage, lignes sans leurs
/// commentaires). Un bloc sans langage (arborescence, sortie de commande)
/// n'est compté que par sa présence.
fn fences(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur: Option<(String, Vec<String>)> = None;
    for line in text.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("```") {
            match cur.take() {
                Some((lang, lines)) => out.push((lang, lines.join("\n"))),
                None => cur = Some((rest.trim().to_string(), Vec::new())),
            }
            continue;
        }
        if let Some((lang, lines)) = &mut cur {
            if lang.is_empty() {
                continue;
            }
            lines.push(strip_comment(lang, line));
        }
    }
    out
}

fn strip_comment(lang: &str, line: &str) -> String {
    let cut = match lang {
        "sql" | "lingot" => line
            .find(" --")
            .or_else(|| line.trim_start().starts_with("--").then_some(0)),
        "toml" | "sh" | "bash" => line
            .find(" # ")
            .or_else(|| line.trim_start().starts_with('#').then_some(0)),
        "js" | "javascript" | "rust" | "c" => line
            .find(" //")
            .or_else(|| line.trim_start().starts_with("//").then_some(0)),
        "html" => line.find("<!--"),
        _ => None,
    };
    match cut {
        Some(i) => line[..i].trim_end().to_string(),
        None => line.trim_end().to_string(),
    }
}

fn faithful(uri: &str, fr: &str, en: &str) {
    assert!(
        en.len() <= cap(uri),
        "{uri}: {} bytes in English, cap {}",
        en.len(),
        cap(uri)
    );
    let (f, e) = (fences(fr), fences(en));
    assert_eq!(
        f.len(),
        e.len(),
        "{uri}: {} code blocks in French, {} in English",
        f.len(),
        e.len()
    );
    for (i, (a, b)) in f.iter().zip(&e).enumerate() {
        assert_eq!(a, b, "{uri}: code block {} differs from the French one", i + 1);
    }
    // Hors des blocs de code (leurs exemples gardent leur langue).
    let mut inside = false;
    for line in en.lines() {
        if line.trim_start().starts_with("```") {
            inside = !inside;
        } else if !inside {
            assert!(
                !line.contains(" : "),
                "{uri}: a French colon (` : `) is left in the English text: {line}"
            );
        }
    }
}

#[test]
fn every_english_resource_is_faithful_to_the_french_one() {
    let fr = resources::fixed();
    let en = resources::fixed_in(Lang::En);
    let uris = |v: &[resources::Resource]| v.iter().map(|r| r.uri.clone()).collect::<Vec<_>>();
    assert_eq!(
        uris(&fr),
        uris(&en),
        "the English list has the same URIs, in the same order"
    );
    let (refs, recipes) = resources::translated();
    let mut checked = 0;
    for (a, b) in fr.iter().zip(&en) {
        let translated = a.uri == "lingot://spec"
            || refs.iter().any(|s| a.uri == format!("lingot://ref/{s}"))
            || recipes.iter().any(|s| a.uri == format!("lingot://recettes/{s}"));
        if translated {
            assert_ne!(a.text, b.text, "{}: listed as translated, served in French", a.uri);
            assert_ne!(a.description, b.description, "{}: description left in French", a.uri);
            faithful(&a.uri, &a.text, &b.text);
            checked += 1;
        }
    }
    assert!(checked > 0);
    for s in refs
        .iter()
        .map(|s| format!("lingot://ref/{s}"))
        .chain(recipes.iter().map(|s| format!("lingot://recettes/{s}")))
    {
        assert!(
            fr.iter().any(|r| r.uri == s),
            "{s}: an English resource without French twin"
        );
    }
}

#[test]
fn every_english_error_sheet_matches_the_french_one() {
    let fr = resources::sheets();
    let en = resources::sheets_in(Lang::En);
    assert_eq!(fr.len(), en.len());
    for (a, b) in fr.iter().zip(&en) {
        assert_eq!(a.code, b.code);
        assert_ne!(a.cause, b.cause, "{}: cause left in French", a.code);
        assert!(
            !b.title.contains(" : ") && !b.cause.contains(" : "),
            "{}: a French colon is left",
            a.code
        );
        // Les exemples sont du code : identiques, commentaires mis à part.
        for (x, y) in [(&a.bad, &b.bad), (&a.good, &b.good)] {
            assert_eq!(x.0, y.0, "{}", a.code);
            let lang = if x.0 == "home" {
                "html"
            } else if x.0 == "toml" {
                "toml"
            } else {
                "sql"
            };
            let strip = |t: &str| t.lines().map(|l| strip_comment(lang, l)).collect::<Vec<_>>().join("\n");
            assert_eq!(strip(&x.1), strip(&y.1), "{}: example differs", a.code);
        }
        let uri = format!("lingot://erreurs/{}", a.code);
        let text = resources::read_in(Lang::En, &uri).unwrap();
        assert!(
            text.len() <= cap(&uri),
            "{uri}: {} bytes, cap {}",
            text.len(),
            cap(&uri)
        );
    }
}

#[test]
fn the_english_core_cites_every_recipe_as_the_french_one() {
    let en = resources::read_in(Lang::En, "lingot://spec").unwrap();
    for r in resources::fixed() {
        if let Some(slug) = r.uri.strip_prefix("lingot://recettes/") {
            assert!(
                en.contains(&format!("`recettes/{slug}`")) || en.contains(&format!("`{slug}`")),
                "{slug} missing from the English index"
            );
        }
    }
}

#[test]
fn the_server_serves_the_language_it_was_started_with() {
    let read = |lang: Lang, uri: &str| {
        let mut server = Server::new(None).with_lang(lang);
        let input = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"resources/read\",\"params\":{{\"uri\":\"{uri}\"}}}}\n{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"resources/list\"}}\n"
        );
        let mut out = Vec::new();
        server.serve(input.as_bytes(), &mut out);
        String::from_utf8(out).unwrap()
    };
    let en = read(Lang::En, "lingot://spec");
    assert!(
        en.contains("# Lingot v0: the core") && en.contains("\"name\":\"Lingot v0: the core\""),
        "{}",
        &en[..300]
    );
    let fr = read(Lang::Fr, "lingot://spec");
    assert!(fr.contains("# Lingot v0 : le cœur"));
    // L'URI d'une fiche d'erreur ne change pas.
    assert!(read(Lang::En, "lingot://erreurs/E0101").contains("\"result\""));
}

/// Chaque fiche de composant anglaise suit la française : mêmes nombres
/// d'éléments obligatoires et de règles, exemple identique, plafond tenu,
/// aucun deux-points à la française dans la prose.
#[test]
fn every_english_component_sheet_matches_the_french_one() {
    use lingot_mcp::resources::Lang;
    use lingot_mcp::ui;
    for c in lingot_ui::components::COMPONENTS {
        let g = lingot_ui::guide::guide(c.name).expect("guide");
        let (req, rules) = ui::guide_en(c.name).unwrap_or_else(|| panic!("{}: no English guide", c.name));
        assert_eq!(req.len(), g.required.len(), "{}: required", c.name);
        assert_eq!(rules.len(), g.rules.len(), "{}: rules", c.name);
        for (e, f) in rules.iter().zip(g.rules) {
            assert_ne!(*e, f.1, "{}: rule left in French", c.name);
        }
        let uri = format!("{}{}", ui::SHEET_PREFIX, c.name);
        let fr = ui::read_in(Lang::Fr, &uri).unwrap();
        let en = ui::read_in(Lang::En, &uri).unwrap();
        assert_eq!(fences(&fr), fences(&en), "{}: example", c.name);
        let prose = en.split("```").step_by(2).collect::<String>();
        assert!(
            !prose.contains(" : ") && !prose.contains(" ; "),
            "{}: French punctuation is left: {prose}",
            c.name
        );
        assert!(
            en.len() <= fr.len() * 11 / 10 + 50,
            "{}: {} > {}",
            c.name,
            en.len(),
            fr.len()
        );
    }
    for uri in ["lingot://ui", "lingot://ui/classes"] {
        let en = lingot_mcp::resources::read_in(Lang::En, uri).unwrap();
        let fr = lingot_mcp::resources::read(uri).unwrap();
        assert_eq!(fences(&fr), fences(&en), "{uri}");
        let prose = en.split("```").step_by(2).collect::<String>();
        assert!(
            !prose.contains(" : ") && !prose.contains(" ; "),
            "{uri}: French punctuation is left"
        );
    }
}

/// L'exemple anglais : chaque commentaire traduit, le code inchangé.
#[test]
fn the_english_example_has_no_french_comment_left() {
    use lingot_mcp::resources::{EXAMPLE_COMMENTS_EN, Lang, example_in};
    let fr = example_in(Lang::Fr);
    let en = example_in(Lang::En);
    for (f, _) in EXAMPLE_COMMENTS_EN {
        assert!(fr.contains(f), "comment no longer in the example: {f}");
    }
    for line in en.lines() {
        let t = line.trim_start();
        if t.starts_with("-- ") || t.starts_with("<!--") {
            assert!(
                !fr.lines().any(|l| l == line) || t.is_ascii(),
                "French comment left: {line}"
            );
            assert!(!t.contains(" : "), "French comment left: {line}");
        }
    }
    let strip = |s: &str| {
        s.lines()
            .filter(|l| !l.trim_start().starts_with("-- "))
            .skip(3)
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert_eq!(strip(&fr), strip(&en));
}

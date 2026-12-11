//! Cœur et références (11 décembre 2026) : l'index du cœur cite chaque
//! ressource fixe, chaque ressource citée se lit, et aucun renvoi, dans
//! aucune ressource, ne pointe sur une ressource absente.

use lingot_mcp::{Server, resources};
use lingot_syntax::json::{self, Json};

/// Lit une ressource par le serveur, comme un client.
fn served(uri: &str) -> Option<String> {
    let line = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"resources/read","params":{{"uri":"{uri}"}}}}"#);
    let reply = Server::new(None).handle(&line).expect("a reply");
    let j = json::parse(reply.as_bytes()).expect("JSON");
    let Some(Json::Arr(items)) = j.get("result").and_then(|r| r.get("contents")) else {
        return None;
    };
    items[0].get("text").and_then(Json::as_str).map(String::from)
}

/// Toutes les ressources : fixes, fiches d'erreur, fiches de composant.
fn all_texts() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = resources::fixed().into_iter().map(|r| (r.uri, r.text)).collect();
    for s in resources::sheets() {
        out.push((format!("lingot://erreurs/{}", s.code), resources::sheet_text(&s)));
    }
    for c in lingot_ui::components::COMPONENTS {
        let uri = format!("lingot://ui/composants/{}", c.name);
        let text = resources::read(&uri).unwrap_or_else(|| panic!("{uri}: no sheet"));
        out.push((uri, text));
    }
    out
}

fn is_slug(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '/'
}

/// Les renvois d'un texte, sous leurs trois formes : l'URI entière
/// (`lingot://recettes/api`), la forme courte entre accents graves
/// (`ref/vues`, `recettes/api`) et « recette `api` », « recettes `a`, `b` ».
/// Un gabarit (`lingot://erreurs/<code>`, `{nom}`) n'est pas un renvoi.
fn links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    // 1. URI entières.
    for (i, _) in text.match_indices("lingot://") {
        let rest = &text[i..];
        let end = rest
            .char_indices()
            .skip("lingot://".len())
            .find(|(_, c)| !is_slug(*c))
            .map_or(rest.len(), |(n, _)| n);
        let after = rest[end..].chars().next();
        if matches!(after, Some('<' | '{')) {
            continue;
        }
        out.push(rest[..end].trim_end_matches('/').to_string());
    }
    // 2. Formes courtes entre accents graves.
    for (n, part) in text.split('`').enumerate() {
        if n % 2 == 1 && (part.starts_with("ref/") || part.starts_with("recettes/")) && part.chars().all(is_slug) {
            out.push(format!("lingot://{part}"));
        }
    }
    // 3. « recette `x` », « recettes `x`, `y` et `z` (détail), `w` ».
    let lower = text.to_lowercase();
    for (i, _) in lower.match_indices("recette") {
        let mut rest = &text[i + "recette".len()..];
        rest = rest.strip_prefix('s').unwrap_or(rest);
        let Some(mut rest) = rest.strip_prefix(" `") else {
            continue;
        };
        loop {
            let Some((name, tail)) = rest.split_once('`') else {
                break;
            };
            out.push(format!("lingot://recettes/{name}"));
            // Une parenthèse d'explication peut suivre le nom.
            let tail = match tail.strip_prefix(" (") {
                Some(t) => t.split_once(')').map_or("", |x| x.1),
                None => tail,
            };
            let next = [", `", " et `", " ou `"].iter().find_map(|sep| tail.strip_prefix(sep));
            match next {
                Some(t) => rest = t,
                None => break,
            }
        }
    }
    out
}

#[test]
fn the_three_forms_of_a_link_are_found() {
    let found = links(
        "Voir `ref/vues`, lingot://recettes/api. Recettes `flux` (`json_each`), `lots` et `fil` ; recette `geo`) ; `lingot://erreurs/<code>`, `lingot://ui/composants/{nom}`, `static/app.css`.",
    );
    assert_eq!(
        found,
        [
            "lingot://recettes/api",
            "lingot://ref/vues",
            "lingot://recettes/flux",
            "lingot://recettes/lots",
            "lingot://recettes/fil",
            "lingot://recettes/geo",
        ]
    );
}

/// Aucun renvoi, dans aucune ressource, ne pointe sur une ressource absente.
#[test]
fn no_link_points_to_a_missing_resource() {
    let texts = all_texts();
    let mut checked = 0;
    for (uri, text) in &texts {
        for link in links(text) {
            assert!(
                served(&link).is_some(),
                "{uri} points to `{link}`, which the server does not serve"
            );
            checked += 1;
        }
    }
    // Les descriptions de la liste renvoient aussi.
    for r in resources::fixed() {
        for link in links(r.description) {
            assert!(served(&link).is_some(), "description of {}: `{link}`", r.uri);
        }
    }
    assert!(checked > 150, "only {checked} links found: the parser lost a form");
}

/// L'index du cœur cite chaque ressource fixe, et rien d'autre que des
/// ressources servies : un agent qui ne lit que le cœur sait tout ce qui
/// existe.
#[test]
fn the_index_of_the_core_names_every_resource() {
    let core = resources::read("lingot://spec").unwrap();
    let (_, index) = core.split_once("\n## Index").expect("the core ends with its index");
    let cited = links(index);
    for link in &cited {
        assert!(served(link).is_some(), "the index cites `{link}`, not served");
    }
    for r in resources::fixed() {
        if r.uri == "lingot://spec" {
            continue;
        }
        assert!(cited.contains(&r.uri), "the index of the core does not cite {}", r.uri);
    }
    // Les deux gabarits d'URI y sont dits, avec leur outil.
    assert!(core.contains("lingot://erreurs/<code>") && index.contains("ui_component"));
}

/// Les ressources du chemin de démarrage existent, et une référence ne
/// répète pas le cœur : elle dit en tête qu'elle le complète.
#[test]
fn references_complete_the_core() {
    for uri in resources::STARTUP {
        assert!(served(uri).is_some(), "{uri}");
    }
    let refs: Vec<_> = resources::fixed()
        .into_iter()
        .filter(|r| r.uri.starts_with("lingot://ref/"))
        .collect();
    assert_eq!(refs.len(), 8);
    for r in refs {
        assert!(r.text.starts_with("# Référence : "), "{}", r.uri);
        assert_eq!(
            served(&r.uri.to_uppercase().replace("LINGOT://REF", "lingot://ref")),
            Some(r.text.clone()),
            "{}: a reference reads whatever the case",
            r.uri
        );
    }
}

/// Ce que la restructuration devait rendre (11 décembre 2026) : les trois
/// précisions de la fiche E0130 et le conseil sur le formulaire refusé.
#[test]
fn the_precisions_cut_for_a_cap_are_back() {
    let sheet = resources::read("lingot://erreurs/E0130").unwrap();
    for needle in [
        "`max_rows_read` (1000 à 100000000)",
        "`backup_dir` (pas `/`, `path` ni son dossier)",
        "`[operator] token_env` et `header` (les deux ou aucune)",
    ] {
        assert!(sheet.contains(needle), "E0130 lost `{needle}`");
    }
    for uri in ["lingot://ref/acces", "lingot://ref/gabarits"] {
        let text = resources::read(uri).unwrap();
        assert!(
            text.to_lowercase()
                .contains("ne propose le formulaire qu'à qui a le droit"),
            "{uri}"
        );
    }
}

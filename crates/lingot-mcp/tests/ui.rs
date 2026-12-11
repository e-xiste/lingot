//! Catalogue des composants pour les agents (9 décembre 2026) : chaque
//! composant connu de `lingot-ui` a sa fiche, sous son budget, sans le
//! vocabulaire de la référence ; chaque exemple passe `lingot check`, et
//! retirer chaque élément obligatoire rend le code que la fiche annonce ;
//! la recette `ecran-crud` compile ; `ui_class` juge comme `lingot check`.

use lingot_check::{SourceSet, check};
use lingot_mcp::ui::{self, context};
use lingot_mcp::{Server, resources};
use lingot_syntax::json::{self, Json};
use lingot_ui::components::COMPONENTS;
use lingot_ui::guide::GUIDES;

fn call(server: &mut Server, method: &str, params: &str) -> Json {
    let line = format!(r#"{{"jsonrpc":"2.0","id":3,"method":"{method}","params":{params}}}"#);
    let reply = server.handle(&line).expect("a reply");
    json::parse(reply.as_bytes()).unwrap_or_else(|| panic!("invalid JSON: {reply}"))
}

fn first_text(j: &Json, list: &str) -> String {
    let Some(Json::Arr(items)) = j.get("result").and_then(|r| r.get(list)) else {
        panic!("no result.{list} in {j:?}")
    };
    items[0].get("text").and_then(Json::as_str).unwrap().to_string()
}

fn is_error(j: &Json) -> bool {
    j.get("result").and_then(|r| r.get("isError")) == Some(&Json::Bool(true))
}

fn clean(uri: &str, text: &str) {
    let lower = text.to_lowercase();
    for word in ["todo", "task", "tâche", "reference/"] {
        assert!(!lower.contains(word), "{uri} contains `{word}`");
    }
}

/// Les codes que rend l'application du contexte avec `home` pour page `/`.
fn codes(home: &str) -> Vec<&'static str> {
    let src = SourceSet {
        toml: Some(context::TOML.into()),
        files: vec![("app.lingot".into(), context::SOURCE.into())],
        templates: vec![
            ("base.html".into(), context::BASE.into()),
            ("home.html".into(), home.into()),
            ("login.html".into(), context::LOGIN.into()),
        ],
        statics: vec![(context::STATIC.0.into(), context::STATIC.1.to_vec())],
        ..Default::default()
    };
    check(&src).errors.iter().map(|e| e.code).collect()
}

#[test]
fn every_component_has_a_sheet_under_its_budget() {
    let mut server = Server::new(None);
    let index = resources::read("lingot://ui").unwrap();
    for c in COMPONENTS {
        let uri = format!("{}{}", ui::SHEET_PREFIX, c.name);
        let sheet = resources::read(&uri).unwrap_or_else(|| panic!("{uri}: no sheet"));
        // Cœur et références (11 décembre 2026), changement délibéré : le plafond
        // est celui de la ressource (`resources::cap`), 1 000 par défaut comme avant.
        assert!(sheet.len() < resources::cap(&uri), "{uri}: {} bytes", sheet.len());
        assert!(sheet.contains("```html"), "{uri}: no example");
        clean(&uri, &sheet);
        let got = call(&mut server, "resources/read", &format!(r#"{{"uri":"{uri}"}}"#));
        assert_eq!(first_text(&got, "contents"), sheet, "{uri}");
        let tool = call(
            &mut server,
            "tools/call",
            &format!(r#"{{"name":"ui_component","arguments":{{"name":"{}"}}}}"#, c.name),
        );
        assert!(!is_error(&tool), "{}", c.name);
        assert_eq!(first_text(&tool, "content"), sheet, "{}", c.name);
        assert!(
            index.contains(&format!("- `{}` ", c.name)),
            "the index misses `{}`",
            c.name
        );
    }
    for uri in ["lingot://ui", "lingot://ui/classes"] {
        let text = resources::read(uri).unwrap();
        // Cœur et références (11 décembre 2026), changement délibéré : le plafond
        // est celui de la ressource (`resources::cap`), 6 000 par défaut comme avant.
        assert!(text.len() < resources::cap(uri), "{uri}: {} bytes", text.len());
        clean(uri, &text);
    }
    clean("ecran-crud", &resources::read("lingot://recettes/ecran-crud").unwrap());
    let templates = format!("{:?}", call(&mut server, "resources/templates/list", "{}"));
    assert!(templates.contains("lingot://ui/composants/{nom}"), "{templates}");
    assert!(resources::read("lingot://ui/composants/nope").is_none());
}

/// Chaque exemple compile dans le contexte que l'index décrit ; sans chacun
/// de ses éléments obligatoires, il rend le code annoncé.
#[test]
fn every_sheet_example_passes_check_and_every_requirement_is_checked() {
    assert_eq!(codes("<p>Nothing.</p>"), Vec::<&str>::new(), "the context itself");
    for g in GUIDES {
        let got = codes(g.example);
        assert!(got.is_empty(), "{}: the example gives {got:?}", g.name);
        for r in g.required {
            let cut = g.example.replacen(r.cut, "", 1);
            let got = codes(&cut);
            assert!(
                got.contains(&r.code),
                "{}: without `{}`, the example gives {got:?}, not {}",
                g.name,
                r.cut,
                r.code
            );
        }
    }
}

/// Un nom d'une autre bibliothèque mène au composant ; un nom inconnu
/// propose le voisin ; plusieurs fiches en un appel.
#[test]
fn ui_component_follows_aliases_and_takes_several_names() {
    let mut server = Server::new(None);
    let modal = call(
        &mut server,
        "tools/call",
        r#"{"name":"ui_component","arguments":{"name":"modal"}}"#,
    );
    let text = first_text(&modal, "content");
    assert!(text.starts_with("`modal` → `ui=\"dialog\"`"), "{text}");
    let typo = call(
        &mut server,
        "tools/call",
        r#"{"name":"ui_component","arguments":{"name":"buton"}}"#,
    );
    assert!(is_error(&typo));
    assert!(first_text(&typo, "content").contains("did you mean `button`?"));
    let three = call(
        &mut server,
        "tools/call",
        r#"{"name":"ui_component","arguments":{"name":"datatable sort, paginator"}}"#,
    );
    let text = first_text(&three, "content");
    for n in ["datatable", "sort", "paginator"] {
        assert!(text.contains(&format!("# ui=\"{n}\"")), "{n}");
    }
}

/// `ui_class` rend le jugement de `lingot check`, classe par classe.
#[test]
fn ui_class_judges_as_check_does() {
    let mut server = Server::new(None);
    let ok = call(
        &mut server,
        "tools/call",
        r#"{"name":"ui_class","arguments":{"class":"flex gap-4 md:grid-cols-2 dark:bg-surface-900 hover:text-primary-600"}}"#,
    );
    assert_eq!(first_text(&ok, "content"), r#"{"ok":true}"#);
    let bad = call(
        &mut server,
        "tools/call",
        r#"{"name":"ui_class","arguments":{"class":"p-4 text-red-550 ui-button-outlined mt-13"}}"#,
    );
    let report = json::parse(first_text(&bad, "content").as_bytes()).unwrap();
    assert_eq!(report.get("ok"), Some(&Json::Bool(false)));
    let Some(Json::Arr(refused)) = report.get("refused") else {
        panic!()
    };
    let classes: Vec<&str> = refused
        .iter()
        .filter_map(|r| r.get("class").and_then(Json::as_str))
        .collect();
    assert_eq!(classes, ["text-red-550", "ui-button-outlined", "mt-13"]);
    let fix = |i: usize| refused[i].get("fix").and_then(Json::as_str).unwrap().to_string();
    assert!(fix(0).contains("did you mean `text-red-50`?"), "{}", fix(0));
    assert!(fix(1).contains("`ui=\"button outlined\"`"), "{}", fix(1));
    for (class, want) in [("text-red-550", false), ("p-4", true)] {
        assert_eq!(lingot_check::ui::class_verdict(class, true).is_ok(), want, "{class}");
    }
    let light = call(
        &mut server,
        "tools/call",
        r#"{"name":"ui_class","arguments":{"class":"dark:bg-surface-900","dark":false}}"#,
    );
    let report = json::parse(first_text(&light, "content").as_bytes()).unwrap();
    assert!(format!("{report:?}").contains("uses `dark:`"), "{report:?}");
}

/// La recette d'écran complet compile telle quelle : ses blocs `sql`, et
/// chaque bloc `html` sous le nom de gabarit écrit juste avant.
#[test]
fn the_crud_recipe_compiles() {
    let text = resources::read("lingot://recettes/ecran-crud").unwrap();
    // Cœur et références (11 décembre 2026), changement délibéré : le plafond
    // est celui de la ressource (`resources::cap`), 2 000 par défaut comme avant.
    assert!(
        text.len() < resources::cap("lingot://recettes/ecran-crud"),
        "{} bytes",
        text.len()
    );
    let mut sql = String::new();
    let mut templates = vec![
        ("base.html".to_string(), context::BASE.to_string()),
        ("login.html".to_string(), context::LOGIN.to_string()),
    ];
    let mut rest = text.as_str();
    let mut before = "";
    while let Some(at) = rest.find("```") {
        let head = &rest[..at];
        let after = &rest[at + 3..];
        let (kind, body) = after.split_once('\n').unwrap();
        let end = body.find("```").unwrap();
        let block = &body[..end];
        if !head.trim().is_empty() {
            before = head.trim().lines().last().unwrap_or("");
        }
        match kind {
            "sql" => sql.push_str(block),
            "html" => {
                let name = before
                    .split('`')
                    .find(|w| w.ends_with(".html"))
                    .unwrap_or_else(|| panic!("no template name before the block: {before}"));
                templates.push((name.to_string(), block.to_string()));
            }
            other => panic!("unexpected block `{other}`"),
        }
        rest = &body[end + 3..];
    }
    assert_eq!(templates.len(), 4, "two templates of the recipe");
    sql.push_str("page \"/login\" () render \"login.html\" layout \"base.html\";\n");
    let src = SourceSet {
        toml: Some(context::TOML.into()),
        files: vec![("app.lingot".into(), sql)],
        templates,
        ..Default::default()
    };
    let errors = check(&src).errors;
    assert!(errors.is_empty(), "{errors:#?}");
    for needle in [
        "ui=\"datatable",
        "ui=\"sort ",
        "ui=\"paginator ",
        "ui=\"empty\"",
        "ui=\"toast",
        "ui=\"dialog\"",
        "ui=\"error\"",
    ] {
        assert!(text.contains(needle), "the recipe lacks `{needle}`");
    }
}

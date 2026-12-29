//! Critères de sortie de `docs/06-mcp.md` : ressources et outils répondent,
//! chaque code a sa fiche, les exemples des fiches sont vrais, aucun mot du
//! domaine de la référence n'apparaît.

use lingot_check::{SourceSet, catalog::CATALOG, check};
use lingot_mcp::{Server, resources};
use lingot_syntax::json::{self, Json};
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn call(server: &mut Server, method: &str, params: &str) -> Json {
    let line = format!(r#"{{"jsonrpc":"2.0","id":7,"method":"{method}","params":{params}}}"#);
    let reply = server.handle(&line).expect("a reply");
    json::parse(reply.as_bytes()).unwrap_or_else(|| panic!("invalid JSON: {reply}"))
}

fn text_of(j: &Json, list: &str) -> String {
    let Some(Json::Arr(items)) = j.get("result").and_then(|r| r.get(list)) else {
        panic!("no result.{list} in {j:?}")
    };
    items[0].get("text").and_then(Json::as_str).unwrap().to_string()
}

fn all_texts() -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = resources::fixed().into_iter().map(|r| (r.uri, r.text)).collect();
    for s in resources::sheets() {
        out.push((format!("lingot://erreurs/{}", s.code), resources::sheet_text(&s)));
    }
    out
}

#[test]
fn every_resource_answers_and_fits_its_budget() {
    let mut server = Server::new(None);
    let listed = call(&mut server, "resources/list", "{}");
    let Some(Json::Arr(items)) = listed.get("result").and_then(|r| r.get("resources")) else {
        panic!()
    };
    // Tranche 3 (9 décembre 2026) : recette `tableau` ajoutée, 38 → 39.
    // Catalogue des composants (9 décembre 2026) : `lingot://ui`,
    // `lingot://ui/classes` et la recette `ecran-crud`, 40 → 43 ; recette
    // `site` (sites publics, même jour), 43 → 44 ; recette
    // `formulaire-direct` (interface riche, tranche 1, même jour), 44 → 45 ;
    // recette `production` (TLS, mise à jour sans coupure, même jour), 45 → 46.
    // Interface riche, tranche 2 (10 décembre 2026) : recettes
    // `tableau-editable` et `markdown`, 46 → 48 (changement délibéré).
    // Interface riche, tranche 3 (10 décembre 2026) : recette `selecteurs`,
    // 48 → 49 (changement délibéré).
    // Magasin d'objets (10 décembre 2026) : recette `stockage`, 49 → 50
    // (changement délibéré).
    // Modules client et carte (10 décembre 2026) : recettes `modules-client`
    // et `carte`, 50 → 52 (changement délibéré).
    // Point d'extension serveur (10 décembre 2026) : recettes `extensions`
    // et `extensions-module`, 52 → 54 (changement délibéré).
    // Banc n° 1 (10 décembre 2026) : recettes `gabarits`, `fonctions`,
    // `mentions` et `fil`, 54 → 58 (changement délibéré).
    // Cœur et références (11 décembre 2026) : huit références par sujet
    // `lingot://ref/<sujet>`, 58 → 66 (changement délibéré).
    // Point d'extension, fichiers et kit (11 décembre 2026) : recettes
    // `extensions-kit` et `extensions-fichiers`, 66 → 68 (changement délibéré).
    // Banc n° 3 (12 décembre 2026) : recettes `roles` et `code`, 68 → 70
    // (changement délibéré).
    // Appel d'extension par ligne (13 décembre 2026) : recette
    // `extensions-vues`, 70 → 71 (changement délibéré).
    // Banc n° 4 (14 décembre 2026) : recette `debit`, 71 → 72 (changement
    // délibéré).
    // Visiteur sans compte (23 décembre 2026, issue #5) : recette
    // `visiteur`, 72 → 73 (changement délibéré).
    // Déploiement en conteneur (29 décembre 2026, issue #17) : recette
    // `deploiement`, 73 → 74 (changement délibéré).
    // Essais déclarés (29 décembre 2026, issue #15) : recette `essais`,
    // 74 → 75 (changement délibéré).
    assert_eq!(
        items.len(),
        75,
        "core, example, catalog, classes, eight references, sixty-three recipes"
    );
    for (uri, text) in all_texts() {
        let got = call(&mut server, "resources/read", &format!(r#"{{"uri":"{uri}"}}"#));
        assert_eq!(text_of(&got, "contents"), text, "{uri}");
        // Cœur et références (11 décembre 2026), changement délibéré de règle :
        // le plafond est celui de la ressource (`resources::cap`), déclaré dans
        // `resources::CAPS` ou repris de sa famille. Avant : 19 500 pour la
        // spécification, 15 000 pour l'exemple, 6 000 pour le catalogue et les
        // classes, 2 000 par recette, 1 000 par fiche, écrits ici. Seuls
        // changent le cœur (19 500 → 12 000) et la fiche E0130 (1 000 → 1 400).
        let cap = resources::cap(&uri);
        assert!(
            text.len() < cap,
            "{uri}: {} bytes for a cap of {cap}. Do not cut a precision to fit: move the detail to a reference (lingot://ref/...), or raise this resource's cap in `resources::CAPS` with its reason",
            text.len()
        );
    }
    // Le chemin de démarrage : ce qu'un agent lit forcément.
    let startup = resources::startup_bytes();
    assert!(
        startup < resources::STARTUP_BUDGET,
        "the startup path (resource list and {:?}) weighs {startup} bytes for a budget of {}: move detail from the core to a reference",
        resources::STARTUP,
        resources::STARTUP_BUDGET
    );
    let missing = call(&mut server, "resources/read", r#"{"uri":"lingot://nope"}"#);
    assert_eq!(
        missing.get("error").and_then(|e| e.get("code")),
        Some(&Json::Num("-32602".into()))
    );
    let templates = call(&mut server, "resources/templates/list", "{}");
    assert!(format!("{templates:?}").contains("lingot://erreurs/{code}"));
}

/// Aucune ressource, aucune description d'outil ne parle du domaine de la
/// référence.
#[test]
fn no_resource_mentions_the_reference_domain() {
    let mut server = Server::new(None);
    let tools = format!("{:?}", call(&mut server, "tools/list", "{}"));
    let mut texts = all_texts();
    texts.push(("tools/list".into(), tools));
    for (uri, text) in texts {
        let lower = text.to_lowercase();
        for word in ["todo", "task", "tâche"] {
            assert!(!lower.contains(word), "{uri} contains `{word}`");
        }
    }
}

const TOML: &str = "name = \"notes\"\n[server]\nport = 8080\n[auth]\nlogin_page = \"/login\"\npassword_min_length = 8\n[data]\npath = \"data/notes.redb\"\n";
const BASE: &str = "
enum color ('red', 'blue');
table notes (
  id id primary key,
  owner id not null references auth_user(id) on delete cascade,
  title text not null,
  color color not null default 'red',
  pinned bool not null default false,
  due date
);
view my_notes() as
  select n.id, n.title, n.color from notes n where n.owner = session.user_id order by n.title, n.id limit 100;
policy my_notes: authenticated;
action add_note(title text) as
begin
  insert into notes (owner, title) values (session.user_id, :title);
end;
policy add_note: authenticated;
page \"/login\" () render \"login.html\";
page \"/\" () load notes = my_notes() render \"home.html\";
";
const LOGIN: &str =
    "<form lingot-action=\"auth_login\"><input name=\"email\"><input name=\"password\"><button>ok</button></form>";
const HOME: &str = "{{#each notes.rows as n}}<p>{{n.title}}</p>{{/each}}<form lingot-action=\"add_note\"><input name=\"title\"></form>";

fn codes(kind: &str, text: &str) -> Vec<&'static str> {
    let (extra, home, toml) = match kind {
        "lingot" => (text, HOME, TOML),
        "home" => ("", text, TOML),
        "toml" => ("", HOME, text),
        other => panic!("unknown kind {other}"),
    };
    let src = SourceSet {
        toml: Some(toml.to_string()),
        files: vec![("app.lingot".into(), format!("{BASE}\n{extra}"))],
        templates: vec![("login.html".into(), LOGIN.into()), ("home.html".into(), home.into())],
        ..Default::default()
    };
    check(&src).errors.iter().map(|e| e.code).collect()
}

/// Chaque code du compilateur a sa fiche ; l'exemple fautif déclenche ce
/// code, l'exemple corrigé compile.
#[test]
fn every_error_code_has_a_true_sheet() {
    let sheets = resources::sheets();
    let listed: Vec<&str> = sheets.iter().map(|s| s.code).collect();
    let catalog: Vec<&str> = CATALOG.iter().map(|c| c.0).collect();
    assert_eq!(listed, catalog);
    for s in &sheets {
        assert!(s.cause.len() > 30, "{}", s.code);
        if s.bad.0 == "none" {
            continue;
        }
        let bad = codes(s.bad.0, &s.bad.1);
        assert!(bad.contains(&s.code), "{}: the bad example gives {bad:?}", s.code);
        let good = if s.good.1.is_empty() {
            Vec::new()
        } else {
            codes(s.good.0, &s.good.1)
        };
        assert!(good.is_empty(), "{}: the fixed example gives {good:?}", s.code);
    }
}

/// L'exemple publié est exactement le dossier `examples/notes/app`, et il
/// passe la vérification.
#[test]
fn the_example_is_complete_and_valid() {
    let app = root().join("examples/notes/app");
    let mut on_disk = Vec::new();
    for dir in ["", "templates", "static"] {
        for e in std::fs::read_dir(app.join(dir)).unwrap().flatten() {
            if e.metadata().unwrap().is_file() {
                let name = e.file_name().to_string_lossy().to_string();
                on_disk.push(if dir.is_empty() { name } else { format!("{dir}/{name}") });
            }
        }
    }
    on_disk.sort();
    let mut published: Vec<String> = resources::EXAMPLE.iter().map(|(p, _)| p.to_string()).collect();
    published.sort();
    assert_eq!(published, on_disk);
    let res = lingot_check::check_dir(&app).unwrap();
    assert!(res.errors.is_empty(), "{:#?}", res.errors);
}

/// La spécification nomme chaque construction dont la référence se sert.
#[test]
fn the_spec_covers_the_constructions_of_the_reference() {
    let spec = resources::read("lingot://spec").unwrap();
    for needle in [
        "enum ",
        "table ",
        "primary key",
        "references",
        "on delete cascade",
        "restrict",
        "unique (",
        "default now()",
        "auth_user",
        "predicate ",
        "view ",
        "returns one",
        "page 20",
        "limit n",
        "left join",
        "group by",
        "order by",
        "filter (where",
        "count(",
        "array(select",
        "exists (",
        "in ('a'",
        "is null or",
        "between",
        "lower(",
        "length(",
        "today()",
        "action ",
        "check ",
        "let ",
        "returning id",
        "insert into",
        "select ...",
        "on conflict do nothing",
        "update ",
        "delete from",
        "return ",
        "policy ",
        "authenticated",
        "public",
        "session.user_id",
        "load ",
        "render ",
        "layout ",
        "{{> content}}",
        "expose view",
        "expose action",
        "status 201",
        "Bearer",
        "next_cursor",
        ".rows",
        "{{#each",
        "{{#if",
        "{{else}}",
        "==",
        "!=",
        "request.error",
        "request.result",
        "params.",
        "lingot-action",
        "lingot-then",
        "auth_signup",
        "auth_login",
        "auth_logout",
        "auth_create_token",
        "lingot.toml",
        "login_page",
        "nulls",
    ] {
        assert!(spec.contains(needle), "the spec does not mention `{needle}`");
    }
}

#[test]
fn tools_answer_and_usage_is_logged() {
    let log_dir = std::env::temp_dir().join(format!("lingot-mcp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&log_dir);
    let mut server = Server::new(Some(log_dir.clone()));
    let app = root().join("examples/notes/app");
    let app = app.to_string_lossy();

    let init = call(
        &mut server,
        "initialize",
        r#"{"protocolVersion":"2025-11-25","capabilities":{}}"#,
    );
    assert!(format!("{init:?}").contains("2025-11-25"));
    let discover = call(
        &mut server,
        "server/discover",
        r#"{"_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28"}}"#,
    );
    assert!(format!("{discover:?}").contains("supportedVersions"));
    let old = call(
        &mut server,
        "tools/list",
        r#"{"_meta":{"io.modelcontextprotocol/protocolVersion":"1900-01-01"}}"#,
    );
    assert_eq!(
        old.get("error").and_then(|e| e.get("code")),
        Some(&Json::Num("-32022".into()))
    );
    assert!(
        server
            .handle(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none()
    );

    let started = std::time::Instant::now();
    let ok = call(
        &mut server,
        "tools/call",
        &format!(r#"{{"name":"lingot_check","arguments":{{"path":"{app}"}}}}"#),
    );
    assert!(
        started.elapsed().as_millis() < 100,
        "lingot_check took {:?}",
        started.elapsed()
    );
    // Banc n° 1 (10 décembre 2026), changement délibéré de règle : le format porte
    // le nombre de causes (erreurs identiques regroupées).
    assert_eq!(
        text_of(&ok, "content"),
        r#"{"ok":true,"total":0,"causes":0,"errors":[]}"#
    );

    // Une application fautive : au plus 20 erreurs, et le total.
    let broken = log_dir.join("broken");
    std::fs::create_dir_all(broken.join("templates")).unwrap();
    std::fs::write(broken.join("lingot.toml"), TOML).unwrap();
    std::fs::write(broken.join("templates/login.html"), LOGIN).unwrap();
    let many: String = (0..30)
        .map(|i| format!("view v{i}() as select n.id from notes n where n.owner = session.user_id limit 1;\n"))
        .collect();
    std::fs::write(
        broken.join("app.lingot"),
        format!(
            "{}{many}",
            BASE.replace("page \"/\" () load notes = my_notes() render \"home.html\";", "")
        ),
    )
    .unwrap();
    let bad = call(
        &mut server,
        "tools/call",
        &format!(
            r#"{{"name":"lingot_check","arguments":{{"path":"{}"}}}}"#,
            broken.to_string_lossy()
        ),
    );
    let report = json::parse(text_of(&bad, "content").as_bytes()).unwrap();
    assert_eq!(report.get("total"), Some(&Json::Num("30".into())));
    let Some(Json::Arr(errors)) = report.get("errors") else {
        panic!()
    };
    assert_eq!(errors.len(), 20);
    assert_eq!(errors[0].get("code").and_then(Json::as_str), Some("E0301"));
    assert!(
        errors[0]
            .get("fix")
            .and_then(Json::as_str)
            .is_some_and(|f| !f.is_empty())
    );

    let plan = call(
        &mut server,
        "tools/call",
        &format!(r#"{{"name":"lingot_explain","arguments":{{"path":"{app}","view":"home"}}}}"#),
    );
    let plan = text_of(&plan, "content");
    assert!(
        plan.contains("\"plan\":[") && plan.contains("\"indexes\":[") && plan.contains("rows_read_bound"),
        "{plan}"
    );
    let unknown = call(
        &mut server,
        "tools/call",
        &format!(r#"{{"name":"lingot_explain","arguments":{{"path":"{app}","view":"nope"}}}}"#),
    );
    assert!(text_of(&unknown, "content").contains("unknown view `nope`; views: home"));
    let access = call(
        &mut server,
        "tools/call",
        &format!(r#"{{"name":"lingot_access","arguments":{{"path":"{app}"}}}}"#),
    );
    let access = text_of(&access, "content");
    assert!(
        access.contains(r#""name":"create_note","kind":"action","policy":"can_edit(:notebook_id)""#),
        "{access}"
    );
    // Un lot JSON-RPC est refusé, pas ignoré ; une fiche se lit en minuscules.
    let batch = server.handle(r#"[{"jsonrpc":"2.0","id":10,"method":"ping"}]"#).unwrap();
    assert!(batch.contains("-32600"), "{batch}");
    assert!(lingot_mcp::resources::read("lingot://erreurs/e0101").is_some());
    let status = call(
        &mut server,
        "tools/call",
        &format!(r#"{{"name":"lingot_dev","arguments":{{"path":"{app}","command":"status"}}}}"#),
    );
    assert_eq!(
        text_of(&status, "content"),
        r#"{"running":false,"url":null,"path":null,"data":null,"last_error":null}"#
    );
    let nope = call(&mut server, "tools/call", r#"{"name":"nope","arguments":{}}"#);
    assert_eq!(
        nope.get("error").and_then(|e| e.get("code")),
        Some(&Json::Num("-32602".into()))
    );

    call(&mut server, "resources/read", r#"{"uri":"lingot://spec"}"#);
    let log = std::fs::read_to_string(log_dir.join("mcp-log.jsonl")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 7, "{log}");
    assert!(lines.iter().all(|l| json::parse(l.as_bytes()).is_some()));
    assert!(lines[0].contains(r#""tool":"lingot_check","codes":[]"#), "{}", lines[0]);
    assert!(lines[1].contains(r#""codes":["E0301","E0301""#), "{}", lines[1]);
    assert!(lines[6].contains(r#""resource":"lingot://spec""#));
    let _ = std::fs::remove_dir_all(&log_dir);
}

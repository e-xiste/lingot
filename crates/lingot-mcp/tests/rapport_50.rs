//! Rapport n° 50 (9 décembre 2026) : boucle stdio (B1), amplification et
//! écho sans borne (B2, B3), types JSON (B8, B13), casse et blancs (B9,
//! B10), noms inconnus (B11), alias (B12), suggestions de classes (B7).

use lingot_mcp::{MAX_LINE, Server};
use lingot_syntax::json::{self, Json};

/// Fait passer `input` par la boucle du serveur ; une réponse par ligne.
fn serve(input: &[u8]) -> Vec<Json> {
    let mut out: Vec<u8> = Vec::new();
    Server::new(None).serve(input, &mut out);
    String::from_utf8(out)
        .expect("UTF-8 replies")
        .lines()
        .map(|l| json::parse(l.as_bytes()).unwrap_or_else(|| panic!("invalid JSON: {l}")))
        .collect()
}

fn ping(id: u32) -> Vec<u8> {
    format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"method\":\"ping\"}}\n").into_bytes()
}

fn id_of(j: &Json) -> Option<&Json> {
    j.get("id")
}

fn error_code(j: &Json) -> Option<&str> {
    match j.get("error").and_then(|e| e.get("code")) {
        Some(Json::Num(n)) => Some(n.as_str()),
        _ => None,
    }
}

fn num(n: &str) -> Json {
    Json::Num(n.into())
}

#[test]
fn b1_an_invalid_utf8_line_gets_a_parse_error_and_the_session_goes_on() {
    for bad in [
        b"\xff\n".to_vec(),
        b"{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"ui_component\",\"arguments\":{\"name\":\"caf\xe9\"}}}\n".to_vec(),
    ] {
        let input = [ping(1), bad, ping(3)].concat();
        let replies = serve(&input);
        assert_eq!(replies.len(), 3, "{replies:?}");
        assert_eq!(id_of(&replies[0]), Some(&num("1")));
        assert_eq!(id_of(&replies[1]), Some(&Json::Null));
        assert_eq!(error_code(&replies[1]), Some("-32700"));
        assert_eq!(id_of(&replies[2]), Some(&num("3")));
    }
}

#[test]
fn b1_crlf_a_last_line_without_newline_and_blank_lines_are_read() {
    let mut input = ping(1);
    input.insert(input.len() - 1, b'\r');
    input.extend_from_slice(b"\n  \r\n");
    let mut last = ping(2);
    last.pop();
    input.extend_from_slice(&last);
    let replies = serve(&input);
    let ids: Vec<Option<&Json>> = replies.iter().map(id_of).collect();
    assert_eq!(ids, [Some(&num("1")), Some(&num("2"))], "{replies:?}");
}

#[test]
fn b1_a_line_too_long_is_skipped_with_an_error() {
    let mut input = b"{\"x\":\"".to_vec();
    input.resize(MAX_LINE + 10, b'a');
    input.extend_from_slice(b"\"}\n");
    input.extend_from_slice(&ping(3));
    let replies = serve(&input);
    assert_eq!(replies.len(), 2, "{replies:?}");
    assert_eq!(error_code(&replies[0]), Some("-32700"));
    assert_eq!(id_of(&replies[1]), Some(&num("3")));
}

fn handle(line: &str) -> Json {
    let reply = Server::new(None).handle(line).expect("a reply");
    json::parse(reply.as_bytes()).unwrap()
}

fn tool(name: &str, args: &str) -> Json {
    handle(&format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"{name}","arguments":{args}}}}}"#
    ))
}

fn text(j: &Json) -> String {
    let Some(Json::Arr(items)) = j.get("result").and_then(|r| r.get("content")) else {
        panic!("no content in {j:?}")
    };
    items[0].get("text").and_then(Json::as_str).unwrap().to_string()
}

fn is_error(j: &Json) -> bool {
    j.get("result").and_then(|r| r.get("isError")) == Some(&Json::Bool(true))
}

fn message(j: &Json) -> String {
    j.get("error")
        .and_then(|e| e.get("message"))
        .and_then(Json::as_str)
        .unwrap_or_else(|| panic!("no error in {j:?}"))
        .to_string()
}

#[test]
fn b13_an_object_id_is_an_invalid_request() {
    for id in [r#"{"x":1}"#, "[1]", "true"] {
        let r = handle(&format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#));
        assert_eq!(error_code(&r), Some("-32600"), "{id}");
        assert_eq!(id_of(&r), Some(&Json::Null));
    }
    for id in ["7", r#""a""#, "null"] {
        let r = handle(&format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#));
        assert!(r.get("result").is_some(), "{id}: {r:?}");
    }
    assert_eq!(error_code(&handle("5")), Some("-32600"));
}

#[test]
fn b8_wrong_json_types_are_named() {
    for (args, want) in [
        (r#"{"name":5}"#, "argument `name` must be a string, not a number"),
        (r#"{"name":null}"#, "argument `name` must be a string, not null"),
        (r#"{"name":["a"]}"#, "argument `name` must be a string, not an array"),
        ("{}", "missing argument `name` (a string)"),
    ] {
        assert_eq!(message(&tool("ui_component", args)), want, "{args}");
    }
    assert_eq!(
        message(&tool("ui_class", r#"{"class":{}}"#)),
        "argument `class` must be a string, not an object"
    );
    for dark in [r#""false""#, "0", "null"] {
        let r = tool("ui_class", &format!(r#"{{"class":"dark:p-4","dark":{dark}}}"#));
        assert!(message(&r).starts_with("argument `dark` must be a boolean"), "{dark}");
    }
    let r = handle(r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":null}"#);
    assert_eq!(message(&r), "missing `name`: the tool to call, a string");
}

#[test]
fn b2_names_are_deduplicated_and_bounded() {
    let r = tool("ui_component", r#"{"name":"dialog dialog Dialog modal"}"#);
    assert!(!is_error(&r));
    assert_eq!(text(&r).matches("# ui=\"dialog\"").count(), 1);
    let r = tool("ui_component", &format!(r#"{{"name":"{}"}}"#, "button ".repeat(500)));
    assert_eq!(text(&r).matches("# ui=\"button\"").count(), 1);
    assert!(text(&r).len() < 1000);
    let r = tool(
        "ui_component",
        r#"{"name":"button input select tag card badge icon menu tabs"}"#,
    );
    assert!(is_error(&r));
    assert!(text(&r).contains("at most 8"), "{}", text(&r));
    let r = tool("ui_component", &format!(r#"{{"name":"{}"}}"#, "button ".repeat(5000)));
    assert!(is_error(&r));
    assert!(text(&r).len() < 400, "{}", text(&r).len());
}

#[test]
fn b3_echoes_are_truncated_and_inputs_bounded() {
    let long = "x".repeat(100_000);
    let r = tool("ui_class", &format!(r#"{{"class":"{long}"}}"#));
    assert!(is_error(&r));
    assert!(text(&r).len() < 400);
    let r = tool("ui_class", &format!(r#"{{"class":"{}"}}"#, "y".repeat(3000)));
    assert!(text(&r).len() < 1000, "{}", text(&r).len());
    assert!(text(&r).contains('…'));
    let r = handle(&format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{{"uri":"lingot://{long}"}}}}"#
    ));
    assert_eq!(error_code(&r), Some("-32602"));
    let line = format!("{r:?}");
    assert!(line.len() < 400, "{}", line.len());
    let r = handle(&format!(r#"{{"jsonrpc":"2.0","id":5,"method":"{long}"}}"#));
    assert!(message(&r).len() < 200);
}

fn read(uri: &str) -> Option<String> {
    let r = handle(&format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{{"uri":"{uri}"}}}}"#
    ));
    let Some(Json::Arr(items)) = r.get("result").and_then(|r| r.get("contents")) else {
        return None;
    };
    items[0].get("text").and_then(Json::as_str).map(String::from)
}

#[test]
fn b9_b10_case_and_blanks_are_read_alike() {
    assert_eq!(
        read("lingot://ui/composants/BUTTON"),
        read("lingot://ui/composants/button")
    );
    assert!(read("lingot://ui/composants/button").is_some());
    assert_eq!(
        read("lingot://recettes/ECRAN-CRUD"),
        read("lingot://recettes/ecran-crud")
    );
    assert_eq!(read("lingot://erreurs/e0517"), read("lingot://erreurs/E0517"));
    for name in ["BUTTON", "Button", " button\t"] {
        let r = tool(
            "ui_component",
            &format!(r#"{{"name":"{}"}}"#, name.replace('\t', "\\t")),
        );
        assert!(!is_error(&r), "{name}");
        assert!(text(&r).starts_with("# ui=\"button\""), "{name}");
    }
    let r = tool("ui_component", r#"{"name":"Modal"}"#);
    assert!(text(&r).starts_with("`modal` → `ui=\"dialog\"`"), "{}", text(&r));
    for blank in [" ", "\\t\\n", "\\u00a0", ", ,"] {
        let r = tool("ui_component", &format!(r#"{{"name":"{blank}"}}"#));
        assert!(is_error(&r));
        assert!(text(&r).contains("name a component"), "{blank}: {}", text(&r));
    }
}

#[test]
fn b11_every_unknown_name_is_cited() {
    let r = tool("ui_component", r#"{"name":"datatable sort x0 paginator x1"}"#);
    assert!(is_error(&r));
    let t = text(&r);
    assert!(t.contains("`x0`") && t.contains("`x1`"), "{t}");
    assert_eq!(t.matches("components:").count(), 1, "{t}");
}

#[test]
fn b12_aliases_name_their_full_value() {
    for (alias, value) in [
        ("spinner", "icon spinner spin"),
        ("loader", "icon spinner spin"),
        ("offcanvas", "drawer"),
        ("sheet", "drawer"),
        ("popup", "dialog"),
        ("confirm", "dialog"),
        ("navbar", "sidenav"),
        ("pill", "tag rounded"),
    ] {
        let t = text(&tool("ui_component", &format!(r#"{{"name":"{alias}"}}"#)));
        assert!(t.starts_with(&format!("`{alias}` → `ui=\"{value}\"`")), "{t}");
    }
    let t = text(&tool("ui_component", r#"{"name":"dropdown"}"#));
    assert!(t.starts_with("`dropdown` → `ui=\"menu\"`"), "{t}");
    assert!(t.lines().next().unwrap().contains("ui=\"select\""), "{t}");
}

#[test]
fn b7_class_suggestions_ignore_case_and_fractions_are_not_opacity() {
    let r = json::parse(text(&tool("ui_class", r#"{"class":"P-4 md:p-4/2 bg-red-500/50"}"#)).as_bytes()).unwrap();
    let Some(Json::Arr(refused)) = r.get("refused") else {
        panic!("{r:?}")
    };
    let field = |i: usize, k: &str| refused[i].get(k).and_then(Json::as_str).unwrap().to_string();
    assert!(
        field(0, "fix").starts_with("did you mean `p-4`?"),
        "{}",
        field(0, "fix")
    );
    assert!(!field(1, "message").contains("opacity"), "{}", field(1, "message"));
    assert!(field(1, "fix").contains("write `md:p-4`"), "{}", field(1, "fix"));
    assert!(field(2, "message").contains("opacity modifier `/50`"));
}

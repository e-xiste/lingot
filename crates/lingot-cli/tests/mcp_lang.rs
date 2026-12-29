//! `lingot mcp --lang en` par le vrai binaire (#16, 29 décembre 2026) : le
//! découpage des arguments retirait `--lang`, et la commande tombait sur
//! l'usage sans que le test du serveur, qui passe par `with_lang`, le voie.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn spec_title(args: &[&str]) -> Option<String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("lingot");
    let mut stdin = child.stdin.take().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"resources/read","params":{{"uri":"lingot://spec"}}}}"#
    )
    .unwrap();
    let mut line = String::new();
    out.read_line(&mut line).ok();
    drop(stdin);
    child.wait().ok();
    let i = line.find("\"text\":\"# ")? + 10;
    Some(line[i..].split("\\n").next()?.to_string())
}

#[test]
fn mcp_serves_the_language_named_on_the_command_line() {
    let fr = spec_title(&["mcp"]).expect("French");
    let en = spec_title(&["mcp", "--lang", "en"]).expect("--lang en");
    let en2 = spec_title(&["mcp", "--lang=en"]).expect("--lang=en");
    assert_ne!(fr, en);
    assert_eq!(en, en2);
    assert_eq!(spec_title(&["mcp", "--lang", "fr"]).as_deref(), Some(fr.as_str()));
    let bad = Command::new(env!("CARGO_BIN_EXE_lingot"))
        .args(["mcp", "--lang", "de"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("fix:"));
}

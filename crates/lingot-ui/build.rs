//! Les scripts que Lingot sert (`data/js/*.js`) partent sans leurs lignes de
//! commentaire (11 décembre 2026) : la source garde ses explications, la
//! page ne les télécharge pas (15 à 40 % d'octets compressés en moins par
//! module). Seule une ligne entière `// ...` est retirée ; rien d'autre ne
//! change, les numéros de colonne non plus.
//!
//! Garde-fou : un littéral de gabarit laissé ouvert en fin de ligne ou un
//! commentaire `/* */` est refusé ici, car une ligne `//` pourrait alors
//! être du texte.

use std::{env, fs, path::Path};

fn main() {
    let src = Path::new("data/js");
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("js");
    fs::create_dir_all(&out).expect("create OUT_DIR/js");
    println!("cargo:rerun-if-changed=data/js");
    println!("cargo:rerun-if-changed=build.rs");
    for entry in fs::read_dir(src).expect("read data/js") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("js") {
            continue;
        }
        let name = path.file_name().expect("file name");
        let text = fs::read_to_string(&path).expect("read script");
        fs::write(out.join(name), strip(&text, &path.display().to_string())).expect("write script");
    }
}

fn strip(text: &str, file: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    for (n, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        // Un littéral de gabarit se ferme sur sa ligne ; pas de `/*`.
        let (mut quote, mut prev) = (' ', ' ');
        for c in line.chars() {
            if quote == ' ' {
                if matches!(c, '"' | '\'' | '`') {
                    quote = c;
                }
            } else if c == quote && prev != '\\' {
                quote = ' ';
            }
            prev = if prev == '\\' && c == '\\' { ' ' } else { c };
        }
        assert!(
            quote != '`' && !line.contains("/*"),
            "{file}:{}: a template literal left open or a block comment: close the literal on its line and write `//` comments, the build removes whole `//` lines only",
            n + 1
        );
        kept.push_str(line);
        kept.push('\n');
    }
    kept
}

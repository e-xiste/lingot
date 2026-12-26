//! Extension `export` : fichiers d'export du tableau des villes, à partir de
//! la réponse d'une vue `{"rows": [...]}` (`download ... through`).
//! Au plus 10 000 lignes, dans l'ordre reçu. Lingot n'a pas d'export JSON
//! intégré, et son `as csv` ne borne pas le nombre de lignes.

use lingot_kit::File;

const MAX_ROWS: usize = 10_000;

/// Un champ d'une ligne : texte décodé ou nombre tel qu'écrit.
enum Val {
    Text(String),
    Raw(String),
}

/// Lit `{"rows":[{...},...]}` (JSON compact écrit par Lingot, objets plats).
fn rows(doc: &str) -> Option<Vec<Vec<(String, Val)>>> {
    let b = doc.as_bytes();
    let start = doc.find('[')? + 1;
    let mut i = start;
    let mut out = Vec::new();
    loop {
        while i < b.len() && (b[i] == b',' || b[i].is_ascii_whitespace()) {
            i += 1;
        }
        if i >= b.len() || b[i] == b']' || out.len() == MAX_ROWS {
            return Some(out);
        }
        if b[i] != b'{' {
            return None;
        }
        i += 1;
        let mut row = Vec::new();
        loop {
            while i < b.len() && (b[i] == b',' || b[i].is_ascii_whitespace()) {
                i += 1;
            }
            if b.get(i)? == &b'}' {
                i += 1;
                break;
            }
            let (key, j) = string(doc, i)?;
            i = j + 1; // ':'
            if b.get(i)? == &b'"' {
                let (v, j) = string(doc, i)?;
                row.push((key, Val::Text(v)));
                i = j;
            } else {
                let s = i;
                while i < b.len() && !matches!(b[i], b',' | b'}') {
                    i += 1;
                }
                row.push((key, Val::Raw(doc[s..i].to_string())));
            }
        }
        out.push(row);
    }
}

/// Chaîne JSON commençant à `i` (un guillemet) : valeur décodée, position après.
fn string(doc: &str, i: usize) -> Option<(String, usize)> {
    let mut s = String::new();
    let mut it = doc[i + 1..].char_indices();
    while let Some((k, c)) = it.next() {
        match c {
            '"' => return Some((s, i + 1 + k + 1)),
            '\\' => {
                let (_, e) = it.next()?;
                match e {
                    'n' => s.push('\n'),
                    'r' => s.push('\r'),
                    't' => s.push('\t'),
                    'b' => s.push('\u{8}'),
                    'f' => s.push('\u{c}'),
                    'u' => {
                        let mut h = String::new();
                        for _ in 0..4 {
                            h.push(it.next()?.1);
                        }
                        let mut cp = u32::from_str_radix(&h, 16).ok()?;
                        if (0xD800..0xDC00).contains(&cp) {
                            let mut l = String::new();
                            it.next()?;
                            it.next()?;
                            for _ in 0..4 {
                                l.push(it.next()?.1);
                            }
                            let lo = u32::from_str_radix(&l, 16).ok()?;
                            cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                        }
                        s.push(char::from_u32(cp)?);
                    }
                    other => s.push(other),
                }
            }
            _ => s.push(c),
        }
    }
    None
}

fn json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn rows_json(doc: &str) -> Option<File> {
    let mut out = String::from("{\"rows\":[");
    for (n, row) in rows(doc)?.iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        out.push('{');
        for (k, (key, v)) in row.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            json_str(&mut out, key);
            out.push(':');
            match v {
                Val::Text(t) => json_str(&mut out, t),
                Val::Raw(r) => out.push_str(r),
            }
        }
        out.push('}');
    }
    out.push_str("]}");
    Some(File::new("export.json", out))
}

fn csv_cell(out: &mut String, v: &Val) {
    match v {
        Val::Raw(r) => out.push_str(if r == "null" { "" } else { r }),
        Val::Text(t) => {
            // Jamais une formule de tableur ; guillemets si nécessaire.
            let t = if t.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{t}") } else { t.clone() };
            if t.contains([',', '"', '\n', '\r']) {
                out.push('"');
                out.push_str(&t.replace('"', "\"\""));
                out.push('"');
            } else {
                out.push_str(&t);
            }
        }
    }
}

fn rows_csv(doc: &str) -> Option<File> {
    let mut out = String::from("id,name,country,population,lat,lon\n");
    for row in rows(doc)? {
        for (k, (_, v)) in row.iter().enumerate() {
            if k > 0 {
                out.push(',');
            }
            csv_cell(&mut out, v);
        }
        out.push('\n');
    }
    Some(File::new("export.csv", out))
}

lingot_kit::export! {
    fn rows_json(doc: json) -> file;
    fn rows_csv(doc: json) -> file;
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"rows":[{"id":1,"name":"Saint-\"A\", B","country":"FR","population":5,"lat":-1.5,"lon":2},{"id":2,"name":"=x\u00e9","country":"FR","population":0,"lat":0,"lon":0}]}"#;

    #[test]
    fn rows_are_read() {
        let r = rows(DOC).unwrap();
        assert_eq!(r.len(), 2);
        assert!(matches!(&r[0][1].1, Val::Text(t) if t == "Saint-\"A\", B"));
        assert!(matches!(&r[1][1].1, Val::Text(t) if t == "=xé"));
        assert!(matches!(&r[0][4].1, Val::Raw(t) if t == "-1.5"));
    }

    #[test]
    fn csv_quotes_and_neutralises() {
        let mut out = String::new();
        csv_cell(&mut out, &Val::Text("Saint-\"A\", B".into()));
        assert_eq!(out, "\"Saint-\"\"A\"\", B\"");
        let mut out = String::new();
        csv_cell(&mut out, &Val::Text("=x".into()));
        assert_eq!(out, "'=x");
    }

    #[test]
    fn at_most_ten_thousand_rows() {
        let mut doc = String::from("{\"rows\":[");
        for i in 0..10_005 {
            if i > 0 {
                doc.push(',');
            }
            doc.push_str(&format!("{{\"id\":{i},\"name\":\"a\",\"country\":\"FR\",\"population\":1,\"lat\":0,\"lon\":0}}"));
        }
        doc.push_str("]}");
        assert_eq!(rows(&doc).unwrap().len(), 10_000);
    }
}

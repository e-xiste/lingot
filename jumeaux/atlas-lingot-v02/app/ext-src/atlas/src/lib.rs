//! Exports du tableau des villes (`download ... through`) : la réponse de la
//! vue `{"rows": [...]}` devient un fichier CSV ou JSON, coupé à 10 000 lignes.
//! Les lignes de la vue sont des objets plats déjà dans l'ordre du contrat
//! (id, name, country, population, lat, lon) : on les recopie telles quelles.

use lingot_kit::File;

const MAX_ROWS: usize = 10_000;

/// Fin de la chaîne JSON qui commence à `i` (sur le guillemet ouvrant).
fn string_end(b: &[u8], mut i: usize) -> Option<usize> {
    i += 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i + 1),
            _ => i += 1,
        }
    }
    None
}

/// Fin de la valeur qui commence à `i` (objet, tableau, chaîne ou scalaire).
fn value_end(b: &[u8], i: usize) -> Option<usize> {
    match b.get(i)? {
        b'"' => string_end(b, i),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = string_end(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') {
                j += 1;
            }
            Some(j)
        }
    }
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// Les objets du tableau `rows`, en tranches du texte d'origine.
fn rows(doc: &str) -> Option<Vec<&str>> {
    let b = doc.as_bytes();
    let start = doc.find("\"rows\"")? + 6;
    let mut i = skip_ws(b, start);
    if b.get(i)? != &b':' {
        return None;
    }
    i = skip_ws(b, i + 1);
    if b.get(i)? != &b'[' {
        return None;
    }
    i += 1;
    let mut out = Vec::new();
    loop {
        i = skip_ws(b, i);
        match b.get(i)? {
            b']' => break,
            b',' => i += 1,
            _ => {
                let e = value_end(b, i)?;
                if out.len() < MAX_ROWS {
                    out.push(&doc[i..e]);
                }
                i = e;
            }
        }
    }
    Some(out)
}

/// Décode une chaîne JSON (guillemets compris).
fn unescape(s: &str) -> String {
    let inner = &s[1..s.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('b') => out.push('\u{8}'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let h: String = it.by_ref().take(4).collect();
                let mut cp = u32::from_str_radix(&h, 16).unwrap_or(0xfffd);
                if (0xd800..0xdc00).contains(&cp) {
                    let rest: String = it.clone().take(6).collect();
                    if let Some(lo) = rest.strip_prefix("\\u") {
                        if let Ok(l) = u32::from_str_radix(lo, 16) {
                            cp = 0x10000 + ((cp - 0xd800) << 10) + (l - 0xdc00);
                            for _ in 0..6 {
                                it.next();
                            }
                        }
                    }
                }
                out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

/// Valeurs d'un objet plat, dans leur ordre, en texte CSV.
fn cells(obj: &str) -> Option<Vec<String>> {
    let b = obj.as_bytes();
    let mut i = 1;
    let mut out = Vec::new();
    loop {
        i = skip_ws(b, i);
        match b.get(i)? {
            b'}' => break,
            b',' => i += 1,
            b'"' => {
                let k = string_end(b, i)?;
                i = skip_ws(b, k);
                i = skip_ws(b, i + 1); // ':'
                let e = value_end(b, i)?;
                let raw = &obj[i..e];
                out.push(if raw.starts_with('"') {
                    unescape(raw)
                } else if raw == "null" {
                    String::new()
                } else {
                    raw.to_string()
                });
                i = e;
            }
            _ => return None,
        }
    }
    Some(out)
}

fn csv_cell(out: &mut String, v: &str) {
    if v.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&v.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(v);
    }
}

fn cities_csv(doc: &str) -> Option<File> {
    let mut out = String::from("id,name,country,population,lat,lon\n");
    for r in rows(doc)? {
        for (n, v) in cells(r)?.iter().enumerate() {
            if n > 0 {
                out.push(',');
            }
            csv_cell(&mut out, v);
        }
        out.push('\n');
    }
    Some(File::new("cities.csv", out))
}

fn cities_json(doc: &str) -> Option<File> {
    let rows = rows(doc)?;
    let mut out = String::with_capacity(doc.len().min(4_000_000));
    out.push_str("{\"rows\":[");
    for (n, r) in rows.iter().enumerate() {
        if n > 0 {
            out.push(',');
        }
        out.push_str(r);
    }
    out.push_str("]}");
    Some(File::new("cities.json", out))
}

lingot_kit::export! {
    fn cities_csv(doc: json) -> file;
    fn cities_json(doc: json) -> file;
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"rows":[{"id":1,"name":"Lyon","country":"FR","population":5,"lat":45.75,"lon":4.8},{"id":2,"name":"A, \"b\" {x}","country":"FR","population":0,"lat":-1,"lon":2.5}],"next_cursor":null}"#;

    #[test]
    fn rows_are_split() {
        let r = rows(DOC).unwrap();
        assert_eq!(r.len(), 2);
        assert!(r[1].ends_with("2.5}"));
    }

    #[test]
    fn csv_quotes() {
        let r = rows(DOC).unwrap();
        let mut s = String::new();
        for (n, v) in cells(r[1]).unwrap().iter().enumerate() {
            if n > 0 {
                s.push(',');
            }
            csv_cell(&mut s, v);
        }
        assert_eq!(s, r#"2,"A, ""b"" {x}",FR,0,-1,2.5"#);
    }

    #[test]
    fn unicode_escape() {
        assert_eq!(unescape(r#""\u00e9\ud83d\ude00""#), "é😀");
    }
}

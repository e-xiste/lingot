//! Exports du tableau des villes (annexe B) : CSV sans BOM et JSON
//! `{"rows": [...]}`, au plus 10 000 lignes dans l'ordre reçu de la vue.

use lingot_kit::File;

const MAX: usize = 10_000;

/// Une valeur lue telle quelle : texte JSON brut (guillemets et échappements compris)
/// et, pour une chaîne, son texte décodé.
struct Field<'a> { raw: &'a str, text: Option<String> }

/// Lit `{"rows":[{...},...],...}` sans arbre : la vue rend des objets plats
/// (id, name, country, population, lat, lon). Bon marché en carburant.
fn rows(doc: &str) -> Option<Vec<Vec<Field<'_>>>> {
    let b = doc.as_bytes();
    let start = doc.find("\"rows\"")? + 6;
    let mut i = start + doc[start..].find('[')? + 1;
    let mut out = Vec::new();
    loop {
        while i < b.len() && (b[i] as char).is_ascii_whitespace() || (i < b.len() && b[i] == b',') { i += 1; }
        if i >= b.len() || b[i] == b']' || out.len() >= MAX { break; }
        if b[i] != b'{' { return None; }
        i += 1;
        let mut row = Vec::new();
        loop {
            while i < b.len() && (b[i] == b',' || (b[i] as char).is_ascii_whitespace()) { i += 1; }
            if b.get(i)? == &b'}' { i += 1; break; }
            let (_, j) = string(b, i)?; i = j; // clé
            while b[i] != b':' { i += 1; }
            i += 1;
            while (b[i] as char).is_ascii_whitespace() { i += 1; }
            if b[i] == b'"' {
                let (t, j) = string(b, i)?;
                row.push(Field { raw: &doc[i..j], text: Some(t) }); i = j;
            } else {
                let s = i;
                while i < b.len() && !matches!(b[i], b',' | b'}' | b' ' | b'\n') { i += 1; }
                row.push(Field { raw: &doc[s..i], text: None });
            }
        }
        out.push(row);
    }
    Some(out)
}

/// Chaîne JSON à partir de `i` (sur le guillemet) : texte décodé, indice après.
fn string(b: &[u8], mut i: usize) -> Option<(String, usize)> {
    i += 1;
    let mut v: Vec<u8> = Vec::new();
    while i < b.len() {
        match b[i] {
            b'"' => return Some((String::from_utf8(v).ok()?, i + 1)),
            b'\\' => {
                i += 1;
                match *b.get(i)? {
                    b'n' => v.push(b'\n'), b't' => v.push(b'\t'), b'r' => v.push(b'\r'),
                    b'b' => v.push(8), b'f' => v.push(12),
                    b'u' => {
                        let h = |k: usize| u32::from_str_radix(std::str::from_utf8(b.get(k..k + 4)?).ok()?, 16).ok();
                        let mut c = h(i + 1)?; i += 4;
                        if (0xD800..0xDC00).contains(&c) && b.get(i + 1) == Some(&b'\\') {
                            let lo = h(i + 3)?; c = 0x10000 + ((c - 0xD800) << 10) + (lo - 0xDC00); i += 6;
                        }
                        let mut buf = [0u8; 4];
                        v.extend_from_slice(char::from_u32(c)?.encode_utf8(&mut buf).as_bytes());
                    }
                    c => v.push(c),
                }
            }
            c => v.push(c),
        }
        i += 1;
    }
    None
}

fn cell(out: &mut String, f: &Field) {
    let s: &str = f.text.as_deref().unwrap_or(if f.raw == "null" { "" } else { f.raw });
    if s.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(s);
    }
}

fn to_csv(rows: &[Vec<Field>]) -> String {
    let mut out = String::with_capacity(rows.len() * 64 + 40);
    out.push_str("id,name,country,population,lat,lon\n");
    for r in rows {
        for (i, f) in r.iter().enumerate() {
            if i > 0 { out.push(','); }
            cell(&mut out, f);
        }
        out.push('\n');
    }
    out
}

const KEYS: [&str; 6] = ["id", "name", "country", "population", "lat", "lon"];

fn to_json(rows: &[Vec<Field>]) -> String {
    let mut out = String::with_capacity(rows.len() * 120 + 16);
    out.push_str("{\"rows\":[");
    for (k, r) in rows.iter().enumerate() {
        if k > 0 { out.push(','); }
        out.push('{');
        for (i, f) in r.iter().enumerate() {
            if i > 0 { out.push(','); }
            out.push('"'); out.push_str(KEYS.get(i).copied().unwrap_or("x")); out.push_str("\":");
            out.push_str(f.raw);
        }
        out.push('}');
    }
    out.push_str("]}");
    out
}

fn cities_csv(doc: &str) -> Option<File> {
    Some(File::new("cities.csv", to_csv(&rows(doc)?)))
}

fn cities_json(doc: &str) -> Option<File> {
    Some(File::new("cities.json", to_json(&rows(doc)?)))
}

lingot_kit::export! {
    fn cities_csv(doc: json) -> file;
    fn cities_json(doc: json) -> file;
}

#[cfg(test)]
mod tests {
    use super::*;
    const DOC: &str = r#"{"rows":[{"id":1,"name":"Washington, D.C.","country":"US","population":5,"lat":38.9,"lon":-77.03},{"id":2,"name":"Ville \"citée\"","country":"FR","population":0,"lat":1.5,"lon":2}],"next_cursor":null}"#;

    #[test]
    fn csv_quotes() {
        assert_eq!(to_csv(&rows(DOC).unwrap()),
            "id,name,country,population,lat,lon\n1,\"Washington, D.C.\",US,5,38.9,-77.03\n2,\"Ville \"\"citée\"\"\",FR,0,1.5,2\n");
    }

    #[test]
    fn unicode_escape() {
        let d = r#"{"rows":[{"id":3,"name":"\u00e9t\u00e9, \ud83d\ude00","country":"FR","population":1,"lat":-0.5,"lon":null}]}"#;
        assert_eq!(to_csv(&rows(d).unwrap()), "id,name,country,population,lat,lon\n3,\"été, 😀\",FR,1,-0.5,\n");
    }

    #[test]
    fn json_rows() {
        assert_eq!(to_json(&rows(DOC).unwrap()),
            r#"{"rows":[{"id":1,"name":"Washington, D.C.","country":"US","population":5,"lat":38.9,"lon":-77.03},{"id":2,"name":"Ville \"citée\"","country":"FR","population":0,"lat":1.5,"lon":2}]}"#);
    }
}

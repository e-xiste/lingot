//! Exports du tableau des villes (annexe B) : CSV sans BOM et JSON
//! `{"rows": [...]}`, au plus 10 000 lignes dans l'ordre reçu de la vue.

use lingot_kit::{json, json::Value, File};

const MAX: usize = 10_000;
const COLS: [&str; 6] = ["id", "name", "country", "population", "lat", "lon"];

fn rows(doc: &str) -> Option<Vec<Value>> {
    let v = json::parse(doc)?;
    Some(v.get("rows")?.items().iter().take(MAX).cloned().collect())
}

fn raw(v: Option<&Value>) -> String {
    match v {
        Some(Value::Num(n)) => n.clone(),
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

fn cell(out: &mut String, s: &str) {
    if s.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(s);
    }
}

fn to_csv(rows: &[Value]) -> String {
    let mut out = String::from("id,name,country,population,lat,lon\n");
    for r in rows {
        for (i, c) in COLS.iter().enumerate() {
            if i > 0 { out.push(','); }
            cell(&mut out, &raw(r.get(c)));
        }
        out.push('\n');
    }
    out
}

fn to_json(rows: &[Value]) -> String {
    let mut out = String::from("{\"rows\":[");
    for (k, r) in rows.iter().enumerate() {
        if k > 0 { out.push(','); }
        out.push('{');
        for (i, c) in COLS.iter().enumerate() {
            if i > 0 { out.push(','); }
            json::write_str(&mut out, c);
            out.push(':');
            match r.get(c) {
                Some(Value::Str(s)) => json::write_str(&mut out, s),
                Some(Value::Num(n)) => out.push_str(n),
                _ => out.push_str("null"),
            }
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
    fn json_rows() {
        assert_eq!(to_json(&rows(DOC).unwrap()),
            r#"{"rows":[{"id":1,"name":"Washington, D.C.","country":"US","population":5,"lat":38.9,"lon":-77.03},{"id":2,"name":"Ville \"citée\"","country":"FR","population":0,"lat":1.5,"lon":2}]}"#);
    }
}

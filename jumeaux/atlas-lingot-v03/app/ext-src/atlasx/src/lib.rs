//! Exports d'Atlas (annexe B) : la vue `export_rows` rend les villes filtrées ;
//! ce module les trie selon `sort` (que `download` ne transmet pas à une vue),
//! garde les 10 000 premières et écrit le CSV ou le JSON.

use lingot_kit::json::{self, Value};
use lingot_kit::File;

const MAX_ROWS: usize = 10_000;

struct City<'a> {
    id: i64,
    name: &'a str,
    country: &'a str,
    population: i64,
    lat: &'a Value,
    lon: &'a Value,
}

/// Lignes de la vue, triées comme la page des villes, au plus 10 000.
fn sorted(doc: &Value) -> Option<Vec<City<'_>>> {
    let items = doc.get("rows")?.items();
    let mut sort = "-population";
    let mut rows = Vec::with_capacity(items.len());
    for r in items {
        if let Some(k) = r.get("k").and_then(Value::as_str) {
            sort = k;
        }
        rows.push(City {
            id: r.get("id")?.as_i64()?,
            name: r.get("name")?.as_str()?,
            country: r.get("country")?.as_str()?,
            population: r.get("population")?.as_i64()?,
            lat: r.get("lat")?,
            lon: r.get("lon")?,
        });
    }
    match sort {
        "name" => rows.sort_by(|a, b| a.name.cmp(b.name).then(a.id.cmp(&b.id))),
        "-name" => rows.sort_by(|a, b| b.name.cmp(a.name).then(a.id.cmp(&b.id))),
        "population" => rows.sort_by(|a, b| a.population.cmp(&b.population).then(a.id.cmp(&b.id))),
        _ => rows.sort_by(|a, b| b.population.cmp(&a.population).then(a.id.cmp(&b.id))),
    }
    rows.truncate(MAX_ROWS);
    Some(rows)
}

fn csv_cell(out: &mut String, s: &str) {
    if s.contains([',', '"', '\n', '\r']) {
        out.push('"');
        out.push_str(&s.replace('"', "\"\""));
        out.push('"');
    } else {
        out.push_str(s);
    }
}

fn export_csv(doc: &str) -> Option<File> {
    let doc = json::parse(doc)?;
    let rows = sorted(&doc)?;
    let mut out = String::from("id,name,country,population,lat,lon\n");
    for c in rows {
        out.push_str(&c.id.to_string());
        out.push(',');
        csv_cell(&mut out, c.name);
        out.push(',');
        csv_cell(&mut out, c.country);
        out.push(',');
        out.push_str(&c.population.to_string());
        out.push(',');
        out.push_str(&c.lat.text());
        out.push(',');
        out.push_str(&c.lon.text());
        out.push('\n');
    }
    Some(File::new("cities.csv", out))
}

fn export_json(doc: &str) -> Option<File> {
    let doc = json::parse(doc)?;
    let rows = sorted(&doc)?;
    let mut out = String::from("{\"rows\":[");
    for (i, c) in rows.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        out.push_str(&c.id.to_string());
        out.push_str(",\"name\":");
        json::write_str(&mut out, c.name);
        out.push_str(",\"country\":");
        json::write_str(&mut out, c.country);
        out.push_str(",\"population\":");
        out.push_str(&c.population.to_string());
        out.push_str(",\"lat\":");
        out.push_str(&c.lat.to_string());
        out.push_str(",\"lon\":");
        out.push_str(&c.lon.to_string());
        out.push('}');
    }
    out.push_str("]}");
    Some(File::new("cities.json", out))
}

lingot_kit::export! {
    fn export_csv(doc: json) -> file;
    fn export_json(doc: json) -> file;
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{"rows":[
      {"id":3,"name":"Lyon","country":"FR","population":10,"lat":45.7578,"lon":4.832,"k":"name"},
      {"id":1,"name":"Lyon","country":"FR","population":20,"lat":1.5,"lon":-2,"k":"name"},
      {"id":2,"name":"A, \"b\"","country":"FR","population":20,"lat":0,"lon":0,"k":"name"}]}"#;

    #[test]
    fn csv_sorted_and_quoted() {
        let doc = json::parse(DOC).unwrap();
        let rows = sorted(&doc).unwrap();
        let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![2, 1, 3]);
        let mut s = String::new();
        csv_cell(&mut s, "A, \"b\"");
        assert_eq!(s, "\"A, \"\"b\"\"\"");
    }

    #[test]
    fn default_sort_is_population_desc_then_id() {
        let doc = DOC.replace("\"k\":\"name\"", "\"k\":\"-population\"");
        let doc = json::parse(&doc).unwrap();
        let rows = sorted(&doc).unwrap();
        let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }
}

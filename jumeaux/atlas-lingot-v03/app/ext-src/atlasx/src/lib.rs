//! Exports d'Atlas (annexe B) : la vue `export_rows` rend les villes filtrées ;
//! ce module les trie selon `sort` (que `download` ne transmet pas à une vue),
//! garde les 10 000 premières et écrit le CSV ou le JSON.

use lingot_kit::json;
use lingot_kit::File;
use std::borrow::Cow;

const MAX_ROWS: usize = 10_000;

struct City<'a> {
    id: i64,
    name: Cow<'a, str>,
    country: Cow<'a, str>,
    population: i64,
    lat: &'a str,
    lon: &'a str,
}

/// Lecture directe du JSON de la vue (`{"rows":[{...}, ...]}`, objets plats) :
/// bien moins coûteuse en carburant qu'un arbre générique.
struct Scan<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
}

enum Tok<'a> {
    Str(Cow<'a, str>),
    Raw(&'a str),
}

impl<'a> Scan<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.b.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn string(&mut self) -> Option<Cow<'a, str>> {
        self.ws();
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let start = self.i;
        let mut plain = true;
        while self.i < self.b.len() {
            match self.b[self.i] {
                b'"' => break,
                b'\\' => {
                    plain = false;
                    self.i += 2;
                }
                _ => self.i += 1,
            }
        }
        let raw = self.s.get(start..self.i)?;
        self.i += 1;
        if plain {
            return Some(Cow::Borrowed(raw));
        }
        // Rare : une séquence d'échappement ; le parseur du kit la décode.
        let mut quoted = String::with_capacity(raw.len() + 2);
        quoted.push('"');
        quoted.push_str(raw);
        quoted.push('"');
        Some(Cow::Owned(json::parse(&quoted)?.as_str()?.to_string()))
    }
    fn value(&mut self) -> Option<Tok<'a>> {
        self.ws();
        if self.b.get(self.i) == Some(&b'"') {
            return self.string().map(Tok::Str);
        }
        let start = self.i;
        while self.i < self.b.len() && !matches!(self.b[self.i], b',' | b'}' | b']' | b' ' | b'\n') {
            self.i += 1;
        }
        Some(Tok::Raw(self.s.get(start..self.i)?))
    }
}

/// Lignes de la vue, triées comme la page des villes, au plus 10 000.
fn sorted(doc: &str) -> Option<Vec<City<'_>>> {
    let mut p = Scan { s: doc, b: doc.as_bytes(), i: 0 };
    let at = doc.find("\"rows\"")?;
    p.i = at + 6;
    if !p.eat(b':') || !p.eat(b'[') {
        return None;
    }
    let mut sort: Cow<str> = Cow::Borrowed("-population");
    let mut rows = Vec::new();
    if !p.eat(b']') {
        loop {
            if !p.eat(b'{') {
                return None;
            }
            let (mut id, mut pop) = (0i64, 0i64);
            let (mut name, mut country) = (Cow::Borrowed(""), Cow::Borrowed(""));
            let (mut lat, mut lon) = ("null", "null");
            if !p.eat(b'}') {
                loop {
                    let key = p.string()?;
                    if !p.eat(b':') {
                        return None;
                    }
                    let v = p.value()?;
                    match (key.as_ref(), v) {
                        ("id", Tok::Raw(r)) => id = r.parse().ok()?,
                        ("population", Tok::Raw(r)) => pop = r.parse().ok()?,
                        ("name", Tok::Str(t)) => name = t,
                        ("country", Tok::Str(t)) => country = t,
                        ("lat", Tok::Raw(r)) => lat = r,
                        ("lon", Tok::Raw(r)) => lon = r,
                        ("k", Tok::Str(t)) => sort = t,
                        _ => {}
                    }
                    if p.eat(b',') {
                        continue;
                    }
                    if p.eat(b'}') {
                        break;
                    }
                    return None;
                }
            }
            rows.push(City { id, name, country, population: pop, lat, lon });
            if p.eat(b',') {
                continue;
            }
            if p.eat(b']') {
                break;
            }
            return None;
        }
    }
    match sort.as_ref() {
        "name" => rows.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id))),
        "-name" => rows.sort_by(|a, b| b.name.cmp(&a.name).then(a.id.cmp(&b.id))),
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
    let rows = sorted(doc)?;
    let mut out = String::from("id,name,country,population,lat,lon\n");
    for c in rows {
        out.push_str(&c.id.to_string());
        out.push(',');
        csv_cell(&mut out, &c.name);
        out.push(',');
        csv_cell(&mut out, &c.country);
        out.push(',');
        out.push_str(&c.population.to_string());
        out.push(',');
        out.push_str(c.lat);
        out.push(',');
        out.push_str(c.lon);
        out.push('\n');
    }
    Some(File::new("cities.csv", out))
}

fn export_json(doc: &str) -> Option<File> {
    let rows = sorted(doc)?;
    let mut out = String::from("{\"rows\":[");
    for (i, c) in rows.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"id\":");
        out.push_str(&c.id.to_string());
        out.push_str(",\"name\":");
        json::write_str(&mut out, &c.name);
        out.push_str(",\"country\":");
        json::write_str(&mut out, &c.country);
        out.push_str(",\"population\":");
        out.push_str(&c.population.to_string());
        out.push_str(",\"lat\":");
        out.push_str(c.lat);
        out.push_str(",\"lon\":");
        out.push_str(c.lon);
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
      {"id":2,"name":"A, \"b\"","country":"FR","population":20,"lat":0,"lon":0,"k":"name"}],"next_cursor":null}"#;

    #[test]
    fn csv_sorted_and_quoted() {
        let rows = sorted(DOC).unwrap();
        let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![2, 1, 3]);
        let mut s = String::new();
        csv_cell(&mut s, "A, \"b\"");
        assert_eq!(s, "\"A, \"\"b\"\"\"");
        assert_eq!(rows[0].name, "A, \"b\"");
        let csv = String::from_utf8(export_csv(DOC).unwrap().framed()).unwrap();
        assert!(csv.contains("2,\"A, \"\"b\"\"\",FR,20,0,0\n1,Lyon,FR,20,1.5,-2\n3,Lyon,FR,10,45.7578,4.832\n"));
    }

    #[test]
    fn default_sort_is_population_desc_then_id() {
        let doc = DOC.replace("\"k\":\"name\"", "\"k\":\"-population\"");
        let rows = sorted(&doc).unwrap();
        let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }
}

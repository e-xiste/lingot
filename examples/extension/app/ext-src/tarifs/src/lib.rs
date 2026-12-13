//! Code métier de l'exemple : une tarification à règles, la lecture du
//! fichier CSV d'un partenaire, son compte rendu, et l'export des logements.
//! Du Rust ordinaire ; `export!`, en bas, liste ce que la source Lingot
//! déclare. Squelette posé par `lingot ext new`, module construit par
//! `lingot ext build examples/extension/app tarifs`.

use lingot_kit::json::Value;
use lingot_kit::{File, Json, csv};

// ---- (i) Calcul pur : tarification à règles ----

/// Prix d'un séjour, en centimes.
///
/// Règles, dans l'ordre :
/// 1. tarif de base par nuit, majoré de 40 % en haute saison (`high`) et
///    réduit de 15 % en basse saison (`low`) ;
/// 2. au-delà de deux personnes, 12 % du tarif de nuit par personne en plus ;
/// 3. remise de durée : 5 % dès 3 nuits, 10 % dès 7, 20 % dès 28 ;
/// 4. frais de ménage fixes de 45,00, offerts dès 7 nuits ;
/// 5. arrondi à la dizaine de centimes inférieure.
///
/// `None` : demande hors du barème (saison inconnue, nombres hors bornes).
pub fn stay_price(base_cents: i64, nights: i64, guests: i64, season: &str) -> Option<i64> {
    if !(1..=365).contains(&nights) || !(1..=12).contains(&guests) || !(0..=10_000_000).contains(&base_cents) {
        return None;
    }
    let night = match season {
        "high" => base_cents * 140 / 100,
        "mid" => base_cents,
        "low" => base_cents * 85 / 100,
        _ => return None,
    };
    let extra = (guests - 2).max(0) * night * 12 / 100;
    let stay = (night + extra) * nights;
    let discount = match nights {
        28.. => 20,
        7.. => 10,
        3.. => 5,
        _ => 0,
    };
    let cleaning = if nights >= 7 { 0 } else { 4_500 };
    let total = stay * (100 - discount) / 100 + cleaning;
    Some(total / 10 * 10)
}

/// `extern function quote(...) returns int`. Hors barème : -1 (un `int` n'a
/// pas de `null` à cette frontière).
fn quote(base_cents: i64, nights: i64, guests: i64, season: &str) -> i64 {
    stay_price(base_cents, nights, guests, season).unwrap_or(-1)
}

// ---- (ii) Import : le CSV d'un partenaire devient un document JSON ----

/// Un prix écrit `129.90`, `129,9` ou `129` devient des centimes.
fn cents(s: &str) -> Option<i64> {
    let s = s.trim().replace(',', ".");
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    if whole.is_empty() || frac.len() > 2 || !whole.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let frac = format!("{frac:0<2}");
    whole
        .parse::<i64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(frac.parse::<i64>().ok()?)
}

/// Une ligne lue : le logement, ou la raison de son refus.
enum Line {
    Listing {
        reference: String,
        title: String,
        base_cents: i64,
        season: String,
    },
    Refused(&'static str),
}

/// Lit le flux d'un partenaire : une ligne d'en-tête
/// `reference,title,price,season`, dans n'importe quel ordre, séparée par
/// `,` ou `;`, puis une ligne par logement. `None` : flux illisible
/// (guillemet non fermé, colonne absente, pas de l'UTF-8).
fn read_feed(bytes: &[u8], sep: char) -> Option<Vec<Line>> {
    let rows = csv::parse(bytes, sep)?;
    let header = rows.first()?;
    let col = |name: &str| header.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
    let (reference, title, price, season) = (col("reference")?, col("title")?, col("price")?, col("season")?);
    let mut out = Vec::with_capacity(rows.len() - 1);
    for row in &rows[1..] {
        let get = |i: usize| row.get(i).map(|s| s.trim()).unwrap_or("");
        let season_v = get(season).to_ascii_lowercase();
        out.push(match cents(get(price)) {
            _ if get(reference).is_empty() => Line::Refused("no reference"),
            None => Line::Refused("unreadable price"),
            Some(_) if !matches!(season_v.as_str(), "high" | "mid" | "low") => Line::Refused("unknown season"),
            Some(base_cents) => Line::Listing {
                reference: get(reference).to_string(),
                title: get(title).to_string(),
                base_cents,
                season: season_v,
            },
        });
    }
    Some(out)
}

/// Les logements lus, en JSON :
/// `[{"reference": "...", "title": "...", "base_cents": 12990, "season": "mid"}]`.
/// Une ligne fautive est écartée, pas le flux.
fn feed_json(lines: &[Line]) -> Json {
    let mut out = String::from("[");
    for line in lines {
        let Line::Listing {
            reference,
            title,
            base_cents,
            season,
        } = line
        else {
            continue;
        };
        if out.len() > 1 {
            out.push(',');
        }
        out.push_str("{\"reference\":");
        lingot_kit::json::write_str(&mut out, reference);
        out.push_str(",\"title\":");
        lingot_kit::json::write_str(&mut out, title);
        out.push_str(&format!(",\"base_cents\":{base_cents},\"season\":"));
        lingot_kit::json::write_str(&mut out, season);
        out.push('}');
    }
    out.push(']');
    Json(out)
}

/// `extern function parse_feed(csv text) returns json` : le flux collé dans
/// un champ de texte.
fn parse_feed(text: &str) -> Option<Json> {
    Some(feed_json(&read_feed(text.as_bytes(), ',')?))
}

/// `extern function read_listings(doc file) returns json` : le même flux,
/// envoyé comme fichier. Le séparateur se lit à l'en-tête.
fn read_listings(doc: &[u8]) -> Option<Json> {
    Some(feed_json(&read_feed(doc, csv::separator(doc))?))
}

/// `extern function import_report(doc file) returns file` : le compte rendu
/// de l'import, un fichier texte que l'application range à côté du fichier
/// reçu. Une ligne par ligne refusée, avec sa raison.
fn import_report(doc: &[u8]) -> File {
    let mut text = String::new();
    match read_feed(doc, csv::separator(doc)) {
        None => text.push_str("unreadable file: expected a CSV with the columns reference, title, price, season\n"),
        Some(lines) => {
            let kept = lines.iter().filter(|l| matches!(l, Line::Listing { .. })).count();
            text.push_str(&format!(
                "{kept} listing(s) read, {} line(s) refused\n",
                lines.len() - kept
            ));
            for (i, line) in lines.iter().enumerate() {
                if let Line::Refused(why) = line {
                    // Ligne 1 : l'en-tête.
                    text.push_str(&format!("line {}: {why}\n", i + 2));
                }
            }
        }
    }
    File::new("import-report.txt", text)
}

// ---- (iii) Export : les lignes d'une vue deviennent un fichier ----

/// `extern function listings_csv(doc json) returns file` : la route
/// `download ... through listings_csv` passe la réponse de la vue,
/// `{"rows": [{"reference": ..., "title": ..., "base_cents": ..., "season": ...}]}`.
/// Rend un CSV que les tableurs ouvrent, prix en unités.
fn listings_csv(doc: &str) -> Option<File> {
    let doc = lingot_kit::json::parse(doc)?;
    let mut w = csv::Writer::new(',');
    w.row(["reference", "title", "price", "season"]);
    for row in doc.get("rows")?.items() {
        let cell = |key: &str| row.get(key).map(Value::text).unwrap_or_default();
        let cents = row.get("base_cents").and_then(Value::as_i64).unwrap_or(0);
        w.cell(&cell("reference"))
            .cell(&cell("title"))
            .cell(&format!("{}.{:02}", cents / 100, cents % 100))
            .cell(&cell("season"))
            .end_row();
    }
    Some(File::new("listings.csv", w.finish()))
}

// ---- (iv) Par ligne : une valeur calculée pour chaque ligne d'une vue ----

/// Un montant lisible : `109360` donne `1 093,60 €` (espaces insécables).
pub fn money(cents: i64) -> String {
    let units = (cents.unsigned_abs() / 100).to_string();
    let mut out = String::with_capacity(units.len() + 12);
    if cents < 0 {
        out.push('-');
    }
    for (i, c) in units.chars().enumerate() {
        if i > 0 && (units.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out.push_str(&format!(",{:02}\u{a0}€", cents.unsigned_abs() % 100));
    out
}

/// `extern function week_label(base_cents int, season text) returns text` :
/// le prix d'une semaine pour deux, mis en forme. La vue `my_offers`
/// l'appelle pour chaque logement qu'elle rend : le barème reste dans le
/// module, et rien n'est rangé qui serait à recalculer quand il change.
/// Hors barème : `null`.
fn week_label(base_cents: i64, season: &str) -> Option<String> {
    stay_price(base_cents, 7, 2, season).map(money)
}

// ---- Essai des bornes ----

/// `extern function stress(kind int) returns int` : les trois façons de mal
/// finir. 1 : boucle sans fin (carburant) ; 2 : mémoire sans fin ; 3 :
/// panique.
fn stress(kind: i64) -> i64 {
    match kind {
        1 => {
            let mut x = 1u64;
            loop {
                x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
        }
        2 => {
            let mut hold = Vec::new();
            loop {
                hold.push(vec![1u8; 1 << 20]);
            }
        }
        3 => panic!("extension bug"),
        _ => 0,
    }
}

// ---- Ce que la source Lingot déclare ----

lingot_kit::export! {
    fn quote(base_cents: int, nights: int, guests: int, season: text) -> int;
    fn parse_feed(csv: text) -> json;
    fn read_listings(doc: file) -> json;
    fn import_report(doc: file) -> file;
    fn listings_csv(doc: json) -> file;
    fn week_label(base_cents: int, season: text) -> text;
    fn stress(kind: int) -> int;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_is_priced_and_formatted_for_each_row() {
        assert_eq!(money(109_360), "1\u{a0}093,60\u{a0}€");
        assert_eq!(money(5), "0,05\u{a0}€");
        assert_eq!(money(-123_456_789), "-1\u{a0}234\u{a0}567,89\u{a0}€");
        // 7 nuits à 100,00, haute saison, deux personnes : 140 × 7, moins 10 %.
        assert_eq!(week_label(10_000, "high").as_deref(), Some("882,00\u{a0}€"));
        assert_eq!(week_label(10_000, "spring"), None);
    }

    #[test]
    fn quote_follows_the_rules() {
        // 2 nuits, 2 personnes, moyenne saison : 2 × 100,00 + ménage.
        assert_eq!(stay_price(10_000, 2, 2, "mid"), Some(24_500));
        // 7 nuits en haute saison, 4 personnes : (140 + 2 × 16,80) × 7 × 0,9.
        assert_eq!(stay_price(10_000, 7, 4, "high"), Some(109_360));
        assert_eq!(stay_price(10_000, 3, 1, "low"), Some(28_720));
        assert_eq!(stay_price(10_000, 0, 2, "mid"), None);
        assert_eq!(quote(10_000, 2, 2, "winter"), -1);
    }

    const FEED: &str = "title,reference,price,season\n\"Mas, \"\"Le Clos\"\"\",P-1,129.90,high\nStudio,P-2,abc,mid\nGîte,P-3,\"80\",LOW\n";

    #[test]
    fn feed_is_read_and_bad_lines_are_dropped() {
        assert_eq!(
            parse_feed(FEED).unwrap().0,
            r#"[{"reference":"P-1","title":"Mas, \"Le Clos\"","base_cents":12990,"season":"high"},{"reference":"P-3","title":"Gîte","base_cents":8000,"season":"low"}]"#
        );
        assert_eq!(parse_feed("reference,title\n"), None);
        assert_eq!(parse_feed("reference,title,price,season\n\"open"), None);
    }

    #[test]
    fn a_sent_file_is_read_with_its_own_separator() {
        let doc = "\u{feff}reference;title;price;season\r\nP-1;Mas;129,90;high\r\n;Vide;10;mid\r\n";
        assert_eq!(
            read_listings(doc.as_bytes()).unwrap().0,
            r#"[{"reference":"P-1","title":"Mas","base_cents":12990,"season":"high"}]"#
        );
        assert_eq!(read_listings(b"\xff\xfe"), None);
        let report = import_report(doc.as_bytes());
        assert_eq!(report.name, "import-report.txt");
        assert_eq!(
            String::from_utf8(report.bytes).unwrap(),
            "1 listing(s) read, 1 line(s) refused\nline 3: no reference\n"
        );
    }

    #[test]
    fn rows_become_a_csv_file() {
        let doc = r#"{"rows":[{"id":1,"reference":"P-1","title":"Mas, \"Le Clos\"","base_cents":12990,"season":"high"},{"id":2,"reference":"=1+1","title":"x","base_cents":5,"season":"low"}]}"#;
        let file = listings_csv(doc).unwrap();
        assert_eq!(file.name, "listings.csv");
        assert_eq!(
            String::from_utf8(file.bytes).unwrap(),
            "\u{feff}reference,title,price,season\r\nP-1,\"Mas, \"\"Le Clos\"\"\",129.90,high\r\n\"'=1+1\",x,0.05,low\r\n"
        );
        assert_eq!(listings_csv("not json"), None);
    }

    /// Le même code en natif, pour situer l'interpréteur :
    /// `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_native() {
        let mut csv = String::from("reference,title,price,season\n");
        for i in 0..10_000 {
            csv.push_str(&format!("P-{i},\"Logement, numéro {i}\",{}.90,mid\n", 50 + i));
        }
        let n = 100u32;
        let t = std::time::Instant::now();
        let mut len = 0;
        for _ in 0..n {
            len += read_listings(std::hint::black_box(csv.as_bytes())).unwrap().0.len();
        }
        println!(
            "native read_listings, 10 000 lines: {:?} per call ({len})",
            t.elapsed() / n
        );
    }
}

//! Code métier de l'exemple : une tarification à règles et la lecture d'un
//! flux CSV de partenaire. Du Rust ordinaire ; seules les quatre fonctions
//! exportées en bas de fichier connaissent la convention d'appel.

mod abi;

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

// ---- (ii) Transformation de flux : CSV de partenaire vers JSON ----

/// Découpe un CSV (RFC 4180 : guillemets, `""` pour un guillemet, virgules
/// et sauts de ligne admis entre guillemets). `None` : guillemet non fermé.
fn csv_rows(src: &str) -> Option<Vec<Vec<String>>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = src.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if quoted {
        return None;
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Some(rows)
}

fn json_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Un prix écrit `129.90`, `129,9` ou `129` devient des centimes.
fn cents(s: &str) -> Option<i64> {
    let s = s.trim().replace(',', ".");
    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
    if whole.is_empty() || frac.len() > 2 || !whole.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let frac = format!("{frac:0<2}");
    whole.parse::<i64>().ok()?.checked_mul(100)?.checked_add(frac.parse::<i64>().ok()?)
}

/// Lit le flux d'un partenaire : une ligne d'en-tête
/// `reference,title,price,season`, dans n'importe quel ordre, puis une ligne
/// par logement. Rend un tableau JSON
/// `[{"reference": "...", "title": "...", "base_cents": 12990, "season": "mid"}]`.
///
/// `None` : flux illisible (guillemet non fermé, colonne absente). Une
/// ligne fautive (prix illisible, saison inconnue, référence vide) est
/// écartée, pas le flux.
pub fn feed_to_json(csv: &str) -> Option<String> {
    let rows = csv_rows(csv)?;
    let header = rows.first()?;
    let col = |name: &str| header.iter().position(|h| h.trim().eq_ignore_ascii_case(name));
    let (reference, title, price, season) = (col("reference")?, col("title")?, col("price")?, col("season")?);
    let mut out = String::from("[");
    for row in &rows[1..] {
        let get = |i: usize| row.get(i).map(|s| s.trim()).unwrap_or("");
        let Some(base) = cents(get(price)) else { continue };
        let season_v = get(season).to_ascii_lowercase();
        if get(reference).is_empty() || !matches!(season_v.as_str(), "high" | "mid" | "low") {
            continue;
        }
        if out.len() > 1 {
            out.push(',');
        }
        out.push_str("{\"reference\":");
        json_string(&mut out, get(reference));
        out.push_str(",\"title\":");
        json_string(&mut out, get(title));
        out.push_str(&format!(",\"base_cents\":{base},\"season\":"));
        json_string(&mut out, &season_v);
        out.push('}');
    }
    out.push(']');
    Some(out)
}

// ---- Fonctions exportées : ce que la source Lingot déclare ----

/// `extern function quote(base_cents int, nights int, guests int, season text) returns int`
/// Hors barème : -1 (un `int` n'a pas de `null` à cette frontière).
///
/// # Safety
///
/// Appelée par Lingot seulement, selon `abi.rs`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quote(base_cents: i64, nights: i64, guests: i64, season_ptr: u32, season_len: u32) -> i64 {
    // SAFETY : couple (adresse, longueur) d'un argument `text` de Lingot.
    let season = unsafe { abi::text(season_ptr, season_len) };
    stay_price(base_cents, nights, guests, &season).unwrap_or(-1)
}

/// `extern function parse_feed(csv text) returns json`
///
/// # Safety
///
/// Appelée par Lingot seulement, selon `abi.rs`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn parse_feed(ptr: u32, len: u32) -> i64 {
    // SAFETY : couple (adresse, longueur) d'un argument `text` de Lingot.
    let csv = unsafe { abi::text(ptr, len) };
    feed_to_json(&csv).map(abi::ret).unwrap_or(abi::NULL)
}

/// `extern function stress(kind int) returns int` : les trois façons de mal
/// finir, pour les essais des bornes. 1 : boucle sans fin (carburant) ;
/// 2 : mémoire sans fin ; 3 : panique.
#[unsafe(no_mangle)]
pub extern "C" fn stress(kind: i64) -> i64 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_follows_the_rules() {
        // 2 nuits, 2 personnes, moyenne saison : 2 × 100,00 + ménage.
        assert_eq!(stay_price(10_000, 2, 2, "mid"), Some(24_500));
        // 7 nuits en haute saison, 4 personnes : (140 + 2 × 16,80) × 7 × 0,9.
        assert_eq!(stay_price(10_000, 7, 4, "high"), Some(109_360));
        assert_eq!(stay_price(10_000, 3, 1, "low"), Some(28_720));
        assert_eq!(stay_price(10_000, 0, 2, "mid"), None);
        assert_eq!(stay_price(10_000, 2, 2, "winter"), None);
    }

    #[test]
    fn feed_is_read_and_bad_lines_are_dropped() {
        let csv = "title,reference,price,season\n\"Mas, \"\"Le Clos\"\"\",P-1,129.90,high\nStudio,P-2,abc,mid\nGîte,P-3,\"80\",LOW\n";
        assert_eq!(
            feed_to_json(csv).unwrap(),
            r#"[{"reference":"P-1","title":"Mas, \"Le Clos\"","base_cents":12990,"season":"high"},{"reference":"P-3","title":"Gîte","base_cents":8000,"season":"low"}]"#
        );
        assert_eq!(feed_to_json("reference,title\n"), None);
        assert_eq!(feed_to_json("reference,title,price,season\n\"open"), None);
    }

    /// Le même code en natif, pour situer l'interpréteur :
    /// `cargo test --release -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn measure_native() {
        let mut csv = String::from("reference,title,price,season\n");
        for i in 0..500 {
            csv.push_str(&format!("P-{i},\"Logement, numéro {i}\",{}.90,mid\n", 50 + i));
        }
        let n = 2_000u32;
        let t = std::time::Instant::now();
        let mut len = 0;
        for _ in 0..n {
            len += feed_to_json(std::hint::black_box(&csv)).unwrap().len();
        }
        println!("native feed_to_json, 500 lines: {:?} per call ({len})", t.elapsed() / n);
        let n = 20_000_000u32;
        let t = std::time::Instant::now();
        let mut sum = 0;
        for i in 0..n {
            sum += stay_price(std::hint::black_box(10_000), i64::from(i % 30) + 1, 4, std::hint::black_box("high")).unwrap();
        }
        println!("native stay_price: {:?} per call ({sum})", t.elapsed() / n);
    }
}

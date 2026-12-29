# Recipe: write an extension module with the kit

Once: `rustup target add wasm32-unknown-unknown`. Then:

```sh
lingot ext new <app> tarifs     # writes <app>/ext-src/tarifs/: src/lib.rs, Cargo.toml, kit/ (no dependency)
lingot ext build <app> tarifs   # builds and copies <app>/ext/tarifs.wasm
lingot check <app>              # checks the module, notes its fingerprint
```

`ext-src/tarifs/src/lib.rs`: ordinary Rust, and the `export!` list that repeats the `extern function` declarations (same names, same types):

```rust
use lingot_kit::{File, Json, csv, json};

fn quote(base_cents: i64, nights: i64, guests: i64, season: &str) -> i64 {
    let rate = match season { "high" => 140, "low" => 80, _ => 100 };
    if nights < 1 || guests < 1 { return -1; }
    base_cents * nights * rate / 100
}

// CSV file sent -> rows as JSON. `None` returns `null`.
fn read_listings(doc: &[u8]) -> Option<Json> {
    let rows = csv::parse(doc, csv::separator(doc))?;
    let mut out = String::from("[");
    for row in rows.iter().skip(1) {
        if out.len() > 1 { out.push(','); }
        out.push_str("{\"reference\":");
        json::write_str(&mut out, row.first()?);
        out.push_str(",\"title\":");
        json::write_str(&mut out, row.get(1)?);
        out.push('}');
    }
    out.push(']');
    Some(Json(out))
}

// File sent -> file produced.
fn import_report(doc: &[u8]) -> Option<File> {
    let rows = csv::parse(doc, csv::separator(doc))?;
    Some(File::new("report.txt", format!("{} rows\n", rows.len().saturating_sub(1))))
}

// A view's response (`download ... through`) -> file.
fn listings_csv(doc: &str) -> Option<File> {
    let doc = json::parse(doc)?;
    let mut w = csv::Writer::new(',');
    w.row(["reference", "title"]);
    for r in doc.get("rows")?.items() {
        w.row([r.get("reference")?.text(), r.get("title")?.text()]);
    }
    Some(File::new("listings.csv", w.finish()))
}

lingot_kit::export! {
    fn quote(base_cents: int, nights: int, guests: int, season: text) -> int;
    fn read_listings(doc: file) -> json;
    fn import_report(doc: file) -> file;
    fn listings_csv(doc: json) -> file;
}
```

| Lingot | argument | result |
|---|---|---|
| `int`, `decimal(s)` (12.50 as `decimal(2)` is 1250) | `i64` | `i64` |
| `bool` | `bool` | `bool` |
| `text` | `&str` | `String`, `Option<String>` |
| `json` | `&str` | `Json`, `Option<Json>` |
| `file` | `&[u8]` | `File`, `Option<File>` |

- `json`: `parse(&str) -> Option<Value>`, `get("key")`, `items()`, `text()`, `as_i64()`, `as_bool()`, `write_str`. `csv`: `parse`, `separator`, `Writer` (`cell`, `row`, `end_row`, `finish`; formulas neutralized).
- No import (E0550): no `std::time`, `std::fs`, randomness, `wasm-bindgen`, nor a crate that depends on them.
- A `json` returned: 32 nesting levels at most, otherwise `extension_failed`.
- `cargo test` in `ext-src/tarifs/` tries the logic natively. After each `ext build`: `lingot check`.
- `ext build` runs `cargo`: a `build.rs` or a macro of a dependency runs on the machine, outside the sandbox. Add only crates you have read.
- Without the kit, or in another language: `lingot://recettes/extensions-module`.

# Recette : écrire un module d'extension avec le kit

Une fois : `rustup target add wasm32-unknown-unknown`. Puis :

```sh
lingot ext new <app> tarifs     # écrit <app>/ext-src/tarifs/ : src/lib.rs, Cargo.toml, kit/ (aucune dépendance)
lingot ext build <app> tarifs   # construit et copie <app>/ext/tarifs.wasm
lingot check <app>              # contrôle le module, note son empreinte
```

`ext-src/tarifs/src/lib.rs` : du Rust ordinaire, et la liste `export!` qui répète les déclarations `extern function` (mêmes noms, mêmes types) :

```rust
use lingot_kit::{File, Json, csv, json};

fn quote(base_cents: i64, nights: i64, guests: i64, season: &str) -> i64 {
    let rate = match season { "high" => 140, "low" => 80, _ => 100 };
    if nights < 1 || guests < 1 { return -1; }
    base_cents * nights * rate / 100
}

// Fichier CSV envoyé -> lignes en JSON. `None` rend `null`.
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

// Fichier envoyé -> fichier produit.
fn import_report(doc: &[u8]) -> Option<File> {
    let rows = csv::parse(doc, csv::separator(doc))?;
    Some(File::new("report.txt", format!("{} rows\n", rows.len().saturating_sub(1))))
}

// Réponse d'une vue (`download ... through`) -> fichier.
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

| Lingot | argument | résultat |
|---|---|---|
| `int`, `decimal(s)` (12,50 en `decimal(2)` vaut 1250) | `i64` | `i64` |
| `bool` | `bool` | `bool` |
| `text` | `&str` | `String`, `Option<String>` |
| `json` | `&str` | `Json`, `Option<Json>` |
| `file` | `&[u8]` | `File`, `Option<File>` |

- `json` : `parse(&str) -> Option<Value>`, `get("clé")`, `items()`, `text()`, `as_i64()`, `as_bool()`, `write_str`. `csv` : `parse`, `separator`, `Writer` (`cell`, `row`, `end_row`, `finish` ; formules neutralisées).
- Aucun import (E0550) : ni `std::time`, `std::fs`, aléa, `wasm-bindgen`, ni crate qui en dépend.
- Un `json` rendu : 32 niveaux d'imbrication au plus, sinon `extension_failed`.
- `cargo test` dans `ext-src/tarifs/` essaie la logique en natif. Après chaque `ext build` : `lingot check`.
- `ext build` lance `cargo` : un `build.rs` ou une macro d'une dépendance s'exécute sur la machine, hors du bac à sable. N'ajoute que des crates lues.
- Sans le kit, ou dans un autre langage : `lingot://recettes/extensions-module`.

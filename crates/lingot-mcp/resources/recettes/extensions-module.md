# Recette : écrire un module d'extension à la main (convention nue)

Le kit écrit cette colle pour toi : `lingot://recettes/extensions-kit`. Ici, la convention d'appel elle-même, pour un module sans le kit ou dans un autre langage compilé en WebAssembly. Une fois : `rustup target add wasm32-unknown-unknown`. Une crate à côté de l'application, `Cargo.toml` :

```toml
[package]
name = "tarifs"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[profile.release]
opt-level = "s"
lto = true
panic = "abort"
strip = true

[workspace] # vide : un dossier parent est déjà un workspace
```

`src/lib.rs`, pour `extern function quote(base_cents int, nights int, guests int, season text) returns int` :

```rust
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quote(base_cents: i64, nights: i64, guests: i64, season_ptr: u32, season_len: u32) -> i64 {
    let season = unsafe { text(season_ptr, season_len) };
    let rate = match season.as_str() { "high" => 140, "low" => 80, _ => 100 };
    if nights < 1 || guests < 1 { return -1; }
    base_cents * nights * rate / 100
}

// Colle, une fois par module : Lingot y écrit `text`, `json` et `file`.
#[unsafe(no_mangle)]
pub extern "C" fn lingot_alloc(len: u32) -> u32 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1) as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as u32
}
unsafe fn text(ptr: u32, len: u32) -> String {
    let b = unsafe { Vec::from_raw_parts(ptr as *mut u8, len as usize, len.max(1) as usize) };
    String::from_utf8(b).unwrap_or_default()
}
// Résultat `text`, `json` ou `file` : `-> i64`, `ret(chaine)` ; `0` rend `null`.
pub fn ret(s: String) -> i64 {
    let b = s.into_bytes().into_boxed_slice();
    let len = b.len() as u64;
    ((Box::leak(b).as_ptr() as u64) << 32 | len) as i64
}
```

```sh
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/tarifs.wasm ../app/ext/
```

- `int`, `decimal(s)` : `i64` (12,50 en `decimal(2)` vaut 1250) ; `bool` : `i32` ; `text`, `json`, `file` : deux `u32` (adresse, longueur).
- Résultat `file` : les octets du nom, `\n`, puis ceux du contenu, rendus comme un `text` (adresse << 32 | longueur).
- Aucun import (E0550) : ni `std::time`, `std::fs`, aléa, `wasm-bindgen`. Calcul pur admis.
- Teste la logique en natif par `cargo test`, puis `lingot_check`.

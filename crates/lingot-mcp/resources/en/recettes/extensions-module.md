# Recipe: write an extension module by hand (bare convention)

The kit writes this glue for you: `lingot://recettes/extensions-kit`. Here, the calling convention itself, for a module without the kit or in another language compiled to WebAssembly. Once: `rustup target add wasm32-unknown-unknown`. A crate next to the application, `Cargo.toml`:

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

[workspace] # empty: a parent folder is already a workspace
```

`src/lib.rs`, for `extern function quote(base_cents int, nights int, guests int, season text) returns int`:

```rust
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quote(base_cents: i64, nights: i64, guests: i64, season_ptr: u32, season_len: u32) -> i64 {
    let season = unsafe { text(season_ptr, season_len) };
    let rate = match season.as_str() { "high" => 140, "low" => 80, _ => 100 };
    if nights < 1 || guests < 1 { return -1; }
    base_cents * nights * rate / 100
}

// Glue, once per module: Lingot writes `text`, `json` and `file` there.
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
// A `text`, `json` or `file` result: `-> i64`, `ret(string)`; `0` returns `null`.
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

- `int`, `decimal(s)`: `i64` (12.50 as `decimal(2)` is 1250); `bool`: `i32`; `text`, `json`, `file`: two `u32`s (address, length).
- A `file` result: the bytes of the name, `\n`, then those of the content, returned like a `text` (address << 32 | length).
- No import (E0550): no `std::time`, `std::fs`, randomness, `wasm-bindgen`. Pure computation allowed.
- Test the logic natively with `cargo test`, then `lingot_check`.

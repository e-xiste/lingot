//! Module d'essai : des fonctions appelées une fois par ligne d'une vue.

use std::sync::atomic::{AtomicI64, Ordering};

fn text(s: String) -> i64 {
    let bytes = s.into_bytes().into_boxed_slice();
    let len = bytes.len() as u64;
    let ptr = Box::leak(bytes).as_ptr() as u64;
    ((ptr << 32) | len) as i64
}

fn arg<'a>(ptr: u32, len: u32) -> &'a str {
    // SAFETY : l'hôte vient d'écrire `len` octets UTF-8 à l'adresse que
    // `lingot_alloc` lui a rendue ; ils vivent jusqu'à la fin de l'appel.
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    std::str::from_utf8(bytes).unwrap_or("")
}

/// `extern function twice(n int) returns int` : la fonction la plus courte.
#[unsafe(no_mangle)]
pub extern "C" fn twice(n: i64) -> i64 {
    n.wrapping_mul(2)
}

static CALLS: AtomicI64 = AtomicI64::new(0);

/// `extern function nth(n int) returns int` : `n`, plus le nombre d'appels
/// que cette instance a déjà reçus. Avec une instance par appel : `n`.
#[unsafe(no_mangle)]
pub extern "C" fn nth(n: i64) -> i64 {
    n + CALLS.fetch_add(1, Ordering::Relaxed)
}

static mut LAST: Option<String> = None;

/// `extern function previous(t text) returns text` : l'argument de l'appel
/// précédent de cette instance, puis garde `t`. Avec une instance par
/// appel : toujours le texte vide.
#[unsafe(no_mangle)]
pub extern "C" fn previous(ptr: u32, len: u32) -> i64 {
    // SAFETY : un module n'a qu'un fil ; `LAST` n'est lu et écrit qu'ici.
    #[allow(static_mut_refs)]
    let before = unsafe { LAST.replace(arg(ptr, len).to_string()) };
    text(before.unwrap_or_default())
}

/// `extern function amount(cents int, currency text) returns text` : un
/// montant lisible, `1234567` et `EUR` donnent `12 345,67 EUR`.
#[unsafe(no_mangle)]
pub extern "C" fn amount(cents: i64, ptr: u32, len: u32) -> i64 {
    let currency = arg(ptr, len);
    let units = (cents.unsigned_abs() / 100).to_string();
    let mut out = String::with_capacity(units.len() + 12);
    if cents < 0 {
        out.push('-');
    }
    for (i, c) in units.chars().enumerate() {
        if i > 0 && (units.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(c);
    }
    out.push_str(&format!(",{:02} {currency}", cents.unsigned_abs() % 100));
    text(out)
}

/// `extern function score(body text) returns int` : un score de lisibilité
/// sur 100 (longueur des mots et des phrases, mots vides, répétitions).
#[unsafe(no_mangle)]
pub extern "C" fn score(ptr: u32, len: u32) -> i64 {
    const STOP: [&str; 8] = ["le", "la", "les", "de", "des", "un", "une", "et"];
    let body = arg(ptr, len);
    let (mut words, mut letters, mut stops, mut repeats) = (0i64, 0i64, 0i64, 0i64);
    let mut last = "";
    for w in body.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        words += 1;
        letters += w.chars().count() as i64;
        let low = w.to_lowercase();
        if STOP.contains(&low.as_str()) {
            stops += 1;
        }
        if w == last {
            repeats += 1;
        }
        last = w;
    }
    let sentences = body.matches(['.', '!', '?']).count().max(1) as i64;
    if words == 0 {
        return 0;
    }
    let per_word = letters * 10 / words;
    let per_sentence = words / sentences;
    (100 - (per_word - 45).abs() - (per_sentence - 15).abs() - repeats * 5 + stops * 20 / words).clamp(0, 100)
}

/// `extern function boom(n int) returns int` : piège quand `n` vaut 13,
/// boucle sans fin quand il vaut 14 ; sinon `n`.
#[unsafe(no_mangle)]
pub extern "C" fn boom(n: i64) -> i64 {
    match n {
        13 => panic!("row 13"),
        14 => {
            let mut x = 1u64;
            loop {
                x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
            }
        }
        _ => n,
    }
}

/// Réserve `len` octets pour un argument `text`.
#[unsafe(no_mangle)]
pub extern "C" fn lingot_alloc(len: u32) -> u32 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1) as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as u32
}

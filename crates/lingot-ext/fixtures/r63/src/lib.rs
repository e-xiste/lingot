//! Module d'essai du rapport n° 63 : des résultats dont l'appelant choisit
//! la taille, et des appels dont il choisit le coût.

/// L'hôte y copie un argument `text`, `json` ou `file` avant l'appel.
#[unsafe(no_mangle)]
pub extern "C" fn lingot_alloc(len: u32) -> u32 {
    Box::leak(vec![0u8; len as usize].into_boxed_slice()).as_ptr() as u32
}

/// Un résultat : adresse << 32 | longueur.
fn give(bytes: Vec<u8>) -> i64 {
    let b = bytes.into_boxed_slice();
    let len = b.len() as u64;
    let ptr = Box::leak(b).as_ptr() as u64;
    ((ptr << 32) | len) as i64
}

/// `extern function big(n int) returns file` : `n` octets, différents pour
/// chaque `n` (chaque appel range un objet distinct).
#[unsafe(no_mangle)]
pub extern "C" fn big(n: i64) -> i64 {
    let n = n.max(1) as usize;
    let mut out = b"big.bin\n".to_vec();
    let seed = format!("{n}:");
    out.extend_from_slice(seed.as_bytes());
    out.resize(8 + n.max(seed.len()), b'x');
    out.truncate(8 + n);
    give(out)
}

/// `extern function named(n int) returns file` : un nom de `n` émojis (4
/// octets chacun), puis `.txt`.
#[unsafe(no_mangle)]
pub extern "C" fn named(n: i64) -> i64 {
    let mut out = "\u{1F600}".repeat(n.max(0) as usize).into_bytes();
    out.extend_from_slice(b".txt\nx");
    give(out)
}

/// `extern function doc(n int) returns json` : une chaîne JSON de `n`
/// octets, guillemets compris.
#[unsafe(no_mangle)]
pub extern "C" fn doc(n: i64) -> i64 {
    let mut out = vec![b'a'; n.max(2) as usize];
    out[0] = b'"';
    let last = out.len() - 1;
    out[last] = b'"';
    give(out)
}

/// `extern function deep(n int) returns json` : `n` tableaux emboîtés.
#[unsafe(no_mangle)]
pub extern "C" fn deep(n: i64) -> i64 {
    let n = n.max(1) as usize;
    let mut out = vec![b'['; n];
    out.resize(2 * n, b']');
    give(out)
}

/// `extern function words(n int) returns text` : `n` lettres.
#[unsafe(no_mangle)]
pub extern "C" fn words(n: i64) -> i64 {
    give(vec![b'a'; n.max(0) as usize])
}

/// `extern function burn(n int) returns int` : `n` tours de boucle ; sans
/// fin pour `n` négatif.
#[unsafe(no_mangle)]
pub extern "C" fn burn(n: i64) -> i64 {
    let mut acc = 0u64;
    let mut i = 0i64;
    while n < 0 || i < n {
        acc = acc.wrapping_mul(6364136223846793005).wrapping_add(i as u64 | 1);
        i = i.wrapping_add(1);
    }
    (acc & 0xff) as i64
}

/// `extern function hold(n int) returns int` : occupe `n` octets de
/// mémoire (chaque page touchée), rend le nombre de pages.
#[unsafe(no_mangle)]
pub extern "C" fn hold(n: i64) -> i64 {
    let mut v = vec![0u8; n.max(0) as usize];
    let mut pages = 0;
    let mut at = 0;
    while at < v.len() {
        v[at] = 1;
        pages += 1;
        at += 65_536;
    }
    std::hint::black_box(&v);
    pages
}

/// `extern function sized(doc json) returns file` : pour une route
/// `download ... through`, la taille du document reçu.
#[unsafe(no_mangle)]
pub extern "C" fn sized(_ptr: u32, len: u32) -> i64 {
    give(format!("size.txt\n{len}").into_bytes())
}

//! Module d'essai : ce qu'un module fautif ou lent fait subir au serveur.

/// `extern function spin(rounds int) returns int` : un calcul volontairement
/// lent. Rend une valeur qui ne dépend que de `rounds`.
#[unsafe(no_mangle)]
pub extern "C" fn spin(rounds: i64) -> i64 {
    let mut x = 1u64;
    for _ in 0..rounds.max(0) {
        x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
    }
    (x & 0xffff) as i64
}

/// `extern function fill(bytes int) returns text` : un texte de `bytes`
/// octets (8 Mio au plus), pour la borne du résultat.
#[unsafe(no_mangle)]
pub extern "C" fn fill(bytes: i64) -> i64 {
    let text = "x"
        .repeat(bytes.clamp(0, 8 << 20) as usize)
        .into_bytes()
        .into_boxed_slice();
    let len = text.len() as u64;
    let ptr = Box::leak(text).as_ptr() as u64;
    ((ptr << 32) | len) as i64
}

/// `extern function fault(kind int) returns int` : les façons de mal finir.
/// 1 : boucle sans fin ; 2 : mémoire sans fin ; 3 : panique ; 4 : lecture
/// hors de la mémoire ; 5 : division par zéro ; 6 : récursion sans fin.
#[unsafe(no_mangle)]
pub extern "C" fn fault(kind: i64) -> i64 {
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
        4 => {
            let far = std::hint::black_box(0xffff_fff0u32) as *const u64;
            // SAFETY : aucune ; l'adresse est hors de la mémoire du module,
            // et c'est l'essai : l'hôte doit arrêter l'appel par un piège.
            unsafe { far.read_volatile() as i64 }
        }
        5 => std::hint::black_box(7i64) / std::hint::black_box(kind - 5),
        6 => deep(std::hint::black_box(1)),
        _ => 0,
    }
}

#[inline(never)]
fn deep(n: i64) -> i64 {
    if n == 0 {
        0
    } else {
        deep(std::hint::black_box(n + 1)) + 1
    }
}

/// `extern function echo(doc text) returns json` : rend l'argument tel quel,
/// déclaré `json` : un texte qui n'en est pas un doit être refusé par l'hôte.
#[unsafe(no_mangle)]
pub extern "C" fn echo(ptr: u32, len: u32) -> i64 {
    ((u64::from(ptr) << 32) | u64::from(len)) as i64
}

/// Réserve `len` octets pour un argument `text` ou `json`.
#[unsafe(no_mangle)]
pub extern "C" fn lingot_alloc(len: u32) -> u32 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1) as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as u32
}

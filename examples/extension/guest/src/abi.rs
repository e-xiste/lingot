//! Convention d'appel entre Lingot et un module d'extension (prototype).
//!
//! | Type Lingot            | Paramètre WebAssembly      | Résultat WebAssembly            |
//! |------------------------|----------------------------|---------------------------------|
//! | `int`, `decimal(s)`    | `i64` (décimal mis à l'échelle) | `i64`                      |
//! | `bool`                 | `i32` (0 ou 1)             | `i32`                           |
//! | `text`, `json`         | `i32` adresse, `i32` longueur | `i64` : adresse << 32 | longueur ; adresse 0 = `null` |
//!
//! Le module exporte `memory` et `lingot_alloc(longueur) -> adresse` ; Lingot
//! y écrit les arguments `text` et `json` avant l'appel. Le module n'importe
//! rien : il n'a ni horloge, ni aléa, ni fichier, ni réseau. Chaque appel
//! reçoit une instance neuve : rien ne survit d'un appel au suivant.
//!
//! Ce fichier sera fourni par Lingot (`lingot ext new`) dans une livraison
//! complète ; dans le prototype, l'exemple le porte lui-même.

/// Réserve `len` octets dans la mémoire du module et rend leur adresse.
/// Lingot l'appelle une fois par argument `text` ou `json`.
#[unsafe(no_mangle)]
pub extern "C" fn lingot_alloc(len: u32) -> u32 {
    let mut buf = Vec::<u8>::with_capacity(len.max(1) as usize);
    let ptr = buf.as_mut_ptr();
    // La zone appartient désormais à l'appel : elle est reprise par `text`.
    std::mem::forget(buf);
    ptr as u32
}

/// Reprend un argument `text` ou `json` écrit par Lingot.
///
/// # Safety
///
/// `ptr` et `len` sont ceux que Lingot passe pour un argument : une zone
/// rendue par `lingot_alloc(len)`, remplie de `len` octets d'UTF-8 valide
/// (Lingot ne range que de l'UTF-8). Chaque couple n'est repris qu'une fois.
pub unsafe fn text(ptr: u32, len: u32) -> String {
    // SAFETY : la zone vient de `lingot_alloc`, donc d'un `Vec<u8>` de
    // capacité `max(len, 1)`, et l'hôte y a écrit `len` octets.
    let bytes = unsafe { Vec::from_raw_parts(ptr as *mut u8, len as usize, len.max(1) as usize) };
    // Un hôte fautif ne doit pas produire un `String` invalide : le contrôle
    // coûte un passage sur les octets.
    String::from_utf8(bytes).unwrap_or_default()
}

/// Rend un `text` ou un `json` : la zone reste dans la mémoire du module
/// jusqu'à la fin de l'appel, où Lingot la lit puis jette l'instance.
pub fn ret(s: String) -> i64 {
    let bytes = s.into_bytes().into_boxed_slice();
    let len = bytes.len() as u64;
    let ptr = Box::leak(bytes).as_ptr() as u64;
    ((ptr << 32) | len) as i64
}

/// Rend `null`.
pub const NULL: i64 = 0;

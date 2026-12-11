//! Module d'essai : les fichiers qu'un module fautif ou hostile rend.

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

/// `extern function made(kind int) returns file`.
/// 0 : un fichier correct ; 1 : pas de ligne de nom ; 2 : pas de contenu ;
/// 3 : un nom hostile et du HTML actif ; 4 : 3 Mio de contenu ; 5 : `null` ;
/// 6 : un PNG nommé `.html` ; 7 : un nom qui n'est pas de l'UTF-8 ; 8 : un
/// nom vide.
#[unsafe(no_mangle)]
pub extern "C" fn made(kind: i64) -> i64 {
    match kind {
        0 => give(b"notes.txt\nhello".to_vec()),
        1 => give(b"no line feed at all".to_vec()),
        2 => give(b"empty.txt\n".to_vec()),
        3 => give(b"../../etc/pass\x07wd<script>.html\r\n<html><script>alert(1)</script></html>".to_vec()),
        4 => {
            let mut out = b"big.bin\n".to_vec();
            out.resize(out.len() + (3 << 20), b'x');
            give(out)
        }
        5 => 0,
        6 => give(b"page.html\n\x89PNG\r\n\x1a\n0000".to_vec()),
        7 => give(b"\xff\xfe.txt\nx".to_vec()),
        _ => give(b"\nx".to_vec()),
    }
}

/// `extern function weigh(doc file) returns int` : la taille reçue.
#[unsafe(no_mangle)]
pub extern "C" fn weigh(_ptr: u32, len: u32) -> i64 {
    i64::from(len)
}

/// `extern function copy(doc file) returns file` : le même contenu, sous le
/// nom `copy.bin`.
///
/// # Safety
/// L'hôte passe l'adresse et la longueur d'un bloc qu'il vient d'écrire dans
/// la mémoire du module, obtenu par `lingot_alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn copy(ptr: u32, len: u32) -> i64 {
    // SAFETY : voir ci-dessus ; le bloc vit jusqu'à la fin de l'appel.
    let doc = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    let mut out = b"copy.bin\n".to_vec();
    out.extend_from_slice(doc);
    give(out)
}

/// `extern function shout(doc json) returns file` : le document reçu d'une
/// route `download ... through`, rendu tel quel dans un fichier `.html`.
///
/// # Safety
/// Comme `copy`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn shout(ptr: u32, len: u32) -> i64 {
    // SAFETY : voir `copy`.
    let doc = unsafe { std::slice::from_raw_parts(ptr as *const u8, len as usize) };
    let mut out = b"rows.html\n<script>alert(1)</script>".to_vec();
    out.extend_from_slice(doc);
    give(out)
}

//! Version de format de la base.
//!
//! Un binaire écrit dans `meta` le format de données qu'il connaît
//! (`DATA_FORMAT`), et refuse d'ouvrir une base d'un format plus grand : un
//! binaire plus ancien ne connaît pas tous les arbres ni toutes les formes
//! stockées d'une base écrite par un plus récent, et les abîmerait sans le
//! savoir. Le format ne fait que monter : une base relevée au format `N` ne
//! s'ouvre plus qu'avec un binaire de format `N` ou plus.
//!
//! Une base sans format a été écrite par un binaire d'avant cette règle :
//! elle compte pour le format 0, s'ouvre, et reçoit le format courant à sa
//! première ouverture qui écrit.

use crate::db::{Reader, StoreError, WriteTx};
use crate::schema::TREE_META;

/// Format de données de ce binaire. 1 : le premier format inscrit ; il
/// couvre les arbres de `SYS_TREES` et les formes stockées du 7 décembre
/// 2026. Tout ajout d'arbre système ou de forme stockée l'augmente (voir
/// `SYS_TREES`).
///
/// 2 : le type `json` (7 décembre 2026). Colonne `json` dans le modèle
/// enregistré, que le binaire de format 1 ne relit pas ; valeur `json`
/// gardée dans un travail d'effet ou de lot (étiquette 9), qu'il ne décode
/// pas. Toute base ouverte en écriture par ce binaire passe au format 2,
/// qu'elle ait une colonne `json` ou non : la règle la plus simple à tenir,
/// et la plus stricte.
///
/// 3 : l'historique par ligne (`with history`, 8 décembre 2026). Une table
/// `history(<t>)` que chaque écriture de `<t>` doit remplir : un binaire de
/// format 2 écrirait `<t>` sans entrée d'historique. Même règle : toute base
/// ouverte en écriture par ce binaire passe au format 3.
///
/// 4 : l'index de recherche par paquets (8 décembre 2026). Une clé par mot
/// et par paquet de 256 `id`, au lieu d'une par mot et par ligne : un
/// binaire de format 3 lirait ces clés comme des lignes. L'empreinte des
/// index le dit aussi (`buckets`) : une base de format 3 qui a un index de
/// recherche le fait reconstruire par `lingot migrate`. Même règle : toute
/// base ouverte en écriture par ce binaire passe au format 4.
///
/// 5 : le magasin d'objets (10 décembre 2026). Un fichier neuf n'est plus
/// dans l'arbre `files` mais dans le magasin, et sa référence dans
/// `files/refs` : un binaire de format 4 ne le trouverait pas, et ne
/// tiendrait pas le compte des références (`objects`). Même règle : toute
/// base ouverte en écriture par ce binaire passe au format 5.
///
/// 6 : le journal d'écriture en tête (19 décembre 2026, `crate::wal`). Les
/// dernières écritures d'une base arrêtée brutalement sont dans
/// `<base>.wal`, pas encore dans la base : un binaire de format 5 ouvrirait
/// la base sans les rejouer, et les perdrait sans le dire. Une base de
/// format 5 passe au format 6 à sa première ouverture par ce binaire.
///
/// 7 : les petites listes de l'index de trigrammes (31 décembre 2026, #42,
/// `crate::grams`). Un binaire de format 6 ne les lirait pas : ses recherches
/// `contains` manqueraient des lignes sans le dire. Rien n'est à reconstruire,
/// une base de format 6 n'en a pas ; elle passe au format 7 à sa première
/// ouverture par ce binaire.
pub const DATA_FORMAT: u64 = 7;

/// Clé du format dans l'arbre `meta` ; valeur : entier de 8 octets,
/// petit-boutiste, comme les compteurs `seq:`.
pub const KEY_FORMAT: &[u8] = b"data:format";

/// Lit une valeur de format. `None` : illisible.
pub fn decode(v: &[u8]) -> Option<u64> {
    <[u8; 8]>::try_from(v).ok().map(u64::from_le_bytes)
}

/// Le format inscrit dans la base ; 0 sans format.
pub fn recorded(r: &impl Reader) -> Result<u64, StoreError> {
    let mut buf = Vec::new();
    if !r.get(TREE_META, KEY_FORMAT, &mut buf)? {
        return Ok(0);
    }
    decode(&buf).ok_or_else(|| StoreError(unreadable()))
}

/// Relève le format inscrit à `DATA_FORMAT`, jamais vers le bas. Rend `true`
/// s'il a écrit.
pub fn raise(w: &WriteTx) -> Result<bool, StoreError> {
    if recorded(w)? >= DATA_FORMAT {
        return Ok(false);
    }
    w.put(TREE_META, KEY_FORMAT, &DATA_FORMAT.to_le_bytes())?;
    Ok(true)
}

/// Refus d'une base d'un format plus grand que celui du binaire.
pub fn too_new(found: u64) -> String {
    format!(
        "this data file has data format {found}, newer than the data format of this lingot binary ({DATA_FORMAT}); an older binary would lose what the newer one stored: use a lingot binary of format {found} or newer; no data was changed"
    )
}

/// Refus d'une base dont le format ne se lit pas.
pub fn unreadable() -> String {
    format!(
        "the data format recorded in this data file (`meta`, key `data:format`) is unreadable; this lingot binary (data format {DATA_FORMAT}) does not open it. Use the lingot binary that wrote this data file, or restore a backup; no data was changed"
    )
}

/// Contrôle d'ouverture : `Err` si ce binaire ne doit pas ouvrir une base de
/// ce format.
pub fn check(found: u64) -> Result<(), StoreError> {
    if found > DATA_FORMAT {
        return Err(StoreError(too_new(found)));
    }
    Ok(())
}

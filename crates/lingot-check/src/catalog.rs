//! Catalogue des codes d'erreur. Chaque code est stable ; le serveur MCP
//! publie une fiche par code.

/// (code, titre)
pub const CATALOG: &[(&str, &str)] = &[
    ("E0101", "unexpected token"),
    ("E0102", "`create` statement"),
    ("E0103", "identifier is not lowercase"),
    ("E0104", "reserved prefix `auth_`"),
    ("E0105", "lexical error"),
    ("E0110", "SQL construction outside the Lingot subset"),
    ("E0120", "template syntax error"),
    ("E0130", "invalid `lingot.toml`"),
    ("E0201", "unknown table or alias"),
    ("E0202", "unknown column"),
    ("E0203", "unknown parameter"),
    ("E0204", "unknown function or predicate, or wrong number of arguments"),
    ("E0205", "type mismatch"),
    ("E0206", "selected expression without alias"),
    ("E0207", "duplicate name"),
    ("E0208", "unknown type"),
    ("E0209", "invalid table definition"),
    ("E0210", "unqualified column"),
    ("E0211", "unknown view or action"),
    ("E0212", "invalid load argument"),
    ("E0213", "recursive predicate"),
    ("E0214", "invalid aggregate or grouping"),
    ("E0215", "invalid default value"),
    ("E0216", "invalid write statement"),
    ("E0301", "view or action without policy"),
    ("E0302", "duplicate policy"),
    ("E0303", "policy for an unknown or built-in target"),
    ("E0401", "full table scan"),
    ("E0402", "view without `page` or `limit`"),
    ("E0403", "paged sort not served by an index"),
    ("E0404", "invalid `array(select ...)`"),
    ("E0405", "`returns one` view may return several rows"),
    ("E0501", "forbidden interpolation"),
    ("E0502", "non-literal URL"),
    ("E0503", "unknown form field"),
    ("E0504", "required parameter without form field"),
    ("E0505", "unknown or mistyped template path"),
    ("E0506", "template file not found or misplaced inclusion"),
    ("E0507", "invalid form declaration"),
    ("E0508", "invalid page path"),
    ("E0601", "exposed path outside `/api/`"),
    ("E0602", "conflicting routes"),
    ("E0603", "invalid exposition"),
];

pub fn title(code: &str) -> Option<&'static str> {
    CATALOG.iter().find(|c| c.0 == code).map(|c| c.1)
}

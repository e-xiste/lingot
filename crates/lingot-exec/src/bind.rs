//! Liaison des paramètres depuis leur forme texte (URL, formulaire) et
//! écriture des résultats en JSON.

use lingot_check::ir::*;
use lingot_store::value::{parse_text, write_text};
use lingot_syntax::diag::json_str;
use lingot_syntax::json::Json;

/// Paramètre manquant ou mal formé (`invalid_param`) : son nom et ce qui
/// était attendu, pour que l'appelant corrige sans deviner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadParam {
    pub param: String,
    pub expected: String,
}

/// Forme attendue d'un paramètre, en clair.
pub fn expected(def: &ParamDef, enums: &[Vec<String>]) -> String {
    let ty = match def.ty {
        ColType::Id => "id (unsigned integer)".to_string(),
        ColType::Int => "int".to_string(),
        ColType::Bool => "bool (true or false)".to_string(),
        ColType::Text => "text".to_string(),
        ColType::Date => "date (YYYY-MM-DD)".to_string(),
        ColType::Timestamp => "timestamp (RFC 3339)".to_string(),
        // Jamais le type d'un paramètre : le compilateur le refuse.
        ColType::Interval => "interval".to_string(),
        ColType::File => "file (`<input type=\"file\">` in a multipart form)".to_string(),
        ColType::Enum(e) => format!("one of: {}", enums[e as usize].join(", ")),
        ColType::Decimal(s) => format!(
            "decimal({s}): digits, then optionally a point and 1 to {s} digit(s), like 12.{}; no exponent, space, comma or thousands separator",
            &"505050505"[..usize::from(s.min(2))]
        ),
        ColType::Json => format!(
            "json: one JSON document (RFC 8259), without a key twice in one object, at most {} bytes once compact",
            lingot_syntax::json::DOC_MAX_BYTES
        ),
    };
    if def.required { format!("{ty}, required") } else { ty }
}

/// Un identifiant de ligne est dans [1, `MAX_ID`] (rapport n° 40) : `0`
/// vaut « aucune ligne » pour les travaux par lots et les effets, et une
/// valeur au-delà de `MAX_ID` rendrait l'export de l'application
/// inimportable (et ne se lit pas exactement en JavaScript).
fn in_bounds(v: Value) -> Option<Value> {
    match v {
        Value::Id(n) if n == 0 || n > lingot_store::rows::MAX_ID => None,
        v => Some(v),
    }
}

/// Le texte d'un paramètre `text`, fins de ligne normalisées ; tout autre
/// type tel quel.
fn text_of<'a>(def: &ParamDef, s: &'a str) -> std::borrow::Cow<'a, str> {
    if def.ty == ColType::Text {
        newlines(s)
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

fn bad(def: &ParamDef, enums: &[Vec<String>]) -> BadParam {
    BadParam {
        param: def.name.clone(),
        expected: expected(def, enums),
    }
}

/// Fins de ligne d'un texte reçu : `\r\n` et `\r` seul deviennent `\n`
/// (rapport n° 54, m11). Un formulaire envoyé par le navigateur porte
/// `\r\n`, le même envoyé par script `\n` : les règles de longueur et la
/// base voient le même texte quel que soit le chemin.
pub fn newlines(s: &str) -> std::borrow::Cow<'_, str> {
    if s.contains('\r') {
        std::borrow::Cow::Owned(s.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        std::borrow::Cow::Borrowed(s)
    }
}

/// Valeur d'un paramètre à partir de son texte. `form` : une case à cocher
/// absente vaut `false`, cochée sans `value` elle envoie `on`. `Err` : valeur
/// mal formée ou paramètre manquant.
pub fn param_from_text(
    def: &ParamDef,
    raw: Option<&str>,
    enums: &[Vec<String>],
    form: bool,
) -> Result<Value, BadParam> {
    match raw {
        None => {
            if !def.required {
                Ok(def.default.clone())
            } else if form && def.ty == ColType::Bool {
                Ok(Value::Bool(false))
            } else {
                Err(bad(def, enums))
            }
        }
        Some("") => {
            if !def.required {
                // Champ vide : `null` pour un défaut `null`, sinon le défaut.
                Ok(def.default.clone())
            } else if def.ty == ColType::Text {
                Ok(Value::text(""))
            } else {
                Err(bad(def, enums))
            }
        }
        Some("on") if form && def.ty == ColType::Bool => Ok(Value::Bool(true)),
        Some(s) => match parse_text(def.ty, &text_of(def, s), enums).and_then(in_bounds) {
            // Le document `null` d'un `json` est la valeur nulle, comme
            // `{"j": null}` par l'API : défaut s'il est facultatif, refus
            // s'il est requis (rapport n° 29, M3).
            Some(Value::Null) if !def.required => Ok(def.default.clone()),
            Some(Value::Null) => Err(bad(def, enums)),
            Some(v) => Ok(v),
            None => Err(bad(def, enums)),
        },
    }
}

/// Valeur d'un paramètre à partir d'un corps JSON. Les types sont stricts :
/// nombre pour `id` et `int`, booléen pour `bool`, chaîne pour le reste. Un
/// décimal arrive en chaîne (`"12.50"`) ou en nombre (`12.5`) : le nombre est
/// lu sur son texte, tel qu'écrit, jamais par un flottant.
pub fn param_from_json(def: &ParamDef, j: Option<&Json>, enums: &[Vec<String>]) -> Result<Value, BadParam> {
    let json_bad = || {
        let kind = match def.ty {
            ColType::Id | ColType::Int => "JSON number",
            ColType::Decimal(_) => "JSON string or number",
            ColType::Bool => "JSON boolean",
            ColType::Json => "any JSON value",
            _ => "JSON string",
        };
        BadParam {
            param: def.name.clone(),
            expected: format!("{kind}: {}", expected(def, enums)),
        }
    };
    match j {
        None | Some(Json::Null) => {
            if def.required {
                Err(json_bad())
            } else {
                Ok(def.default.clone())
            }
        }
        // Un `json` prend la valeur telle quelle, quelle qu'elle soit : un
        // objet, un tableau, mais aussi une chaîne, qui reste une chaîne JSON
        // (elle n'est pas relue comme un document).
        Some(j) if def.ty == ColType::Json => lingot_syntax::json::canonical_of(j)
            .map(|c| Value::Text(c.into()))
            .ok_or_else(json_bad),
        Some(Json::Bool(b)) if def.ty == ColType::Bool => Ok(Value::Bool(*b)),
        Some(Json::Num(n)) if matches!(def.ty, ColType::Id | ColType::Int | ColType::Decimal(_)) => {
            parse_text(def.ty, n, enums).and_then(in_bounds).ok_or_else(json_bad)
        }
        Some(Json::Str(s)) if !matches!(def.ty, ColType::Id | ColType::Int | ColType::Bool) => {
            parse_text(def.ty, &text_of(def, s), enums).ok_or_else(json_bad)
        }
        _ => Err(json_bad()),
    }
}

/// Écrit une valeur en JSON selon son type.
pub fn json_value(v: &Value, ty: &Ty, enums: &[Vec<String>], out: &mut String) {
    match (v, ty) {
        (Value::Null, _) => out.push_str("null"),
        (Value::List(rows), Ty::List(fields)) => json_rows(rows, fields, enums, out),
        // Liste de valeurs nues : chaque ligne porte une seule valeur.
        (Value::List(rows), Ty::Values(t)) => {
            out.push('[');
            for (i, r) in rows.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                json_value(r.first().unwrap_or(&Value::Null), &Ty::Scalar(*t), enums, out);
            }
            out.push(']');
        }
        // Un décimal sort en chaîne, avec toutes ses décimales : un nombre
        // JSON passerait par un flottant chez qui le lit.
        (Value::Int(_), Ty::Scalar(t @ ColType::Decimal(_))) => {
            out.push('"');
            write_text(v, *t, enums, out);
            out.push('"');
        }
        // Un `json` sort comme JSON, pas comme chaîne : sa forme compacte,
        // vérifiée à l'entrée.
        (Value::Text(doc), Ty::Scalar(ColType::Json)) => out.push_str(doc),
        (Value::Id(_) | Value::Int(_) | Value::Bool(_), Ty::Scalar(t)) => write_text(v, *t, enums, out),
        (_, Ty::Scalar(t)) => {
            let mut s = String::new();
            write_text(v, *t, enums, &mut s);
            out.push_str(&json_str(&s));
        }
        _ => out.push_str("null"),
    }
}

/// Écrit une ligne en objet JSON. Les colonnes d'un alias pointé
/// (`as objet.clé`) forment un objet imbriqué, jamais `null` en bloc : sans
/// ligne jointe par un `left join`, ses valeurs sont `null` une à une.
pub fn json_object(row: &[Value], fields: &[Field], enums: &[Vec<String>], out: &mut String) {
    out.push('{');
    let mut first = true;
    for (v, f) in row.iter().zip(fields) {
        // Alias pointé : l'objet est écrit à la place de sa première clé,
        // d'après les rangs fixés à la compilation ; ses autres clés sont
        // déjà rendues.
        let keys = match &f.object {
            None => None,
            Some(o) if o.keys.is_empty() => continue,
            Some(o) => Some(o),
        };
        if !first {
            out.push(',');
        }
        first = false;
        let Some(o) = keys else {
            out.push_str(&json_str(&f.name));
            out.push(':');
            json_value(v, &f.ty, enums, out);
            continue;
        };
        out.push_str(&json_str(&o.name));
        out.push_str(":{");
        for (n, &k) in o.keys.iter().enumerate() {
            let (Some(v), Some(f)) = (row.get(k), fields.get(k)) else {
                continue;
            };
            if n > 0 {
                out.push(',');
            }
            out.push_str(&json_str(&f.name));
            out.push(':');
            json_value(v, &f.ty, enums, out);
        }
        out.push('}');
    }
    out.push('}');
}

pub fn json_rows(rows: &[Vec<Value>], fields: &[Field], enums: &[Vec<String>], out: &mut String) {
    out.push('[');
    for (i, r) in rows.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        json_object(r, fields, enums, out);
    }
    out.push(']');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rapport n° 40 : un paramètre `id` est dans [1, `MAX_ID`], par le
    /// texte comme par le JSON.
    #[test]
    fn an_id_parameter_is_bounded() {
        let def = ParamDef {
            name: "list_id".into(),
            ty: ColType::Id,
            required: true,
            nullable: false,
            default: Value::Null,
        };
        let max = lingot_store::rows::MAX_ID;
        assert_eq!(param_from_text(&def, Some("1"), &[], false), Ok(Value::Id(1)));
        assert_eq!(
            param_from_text(&def, Some(&max.to_string()), &[], false),
            Ok(Value::Id(max))
        );
        for bad in ["0".to_string(), (max + 1).to_string(), u64::MAX.to_string()] {
            assert!(param_from_text(&def, Some(&bad), &[], false).is_err(), "{bad}");
            assert!(
                param_from_json(&def, Some(&Json::Num(bad.clone())), &[]).is_err(),
                "{bad}"
            );
        }
    }

    /// Rapport n° 54, m11 : un texte a les mêmes fins de ligne par un
    /// formulaire (`\r\n`), par script (`\n`) ou par l'API.
    #[test]
    fn a_text_parameter_has_one_kind_of_newline() {
        let def = ParamDef {
            name: "body".into(),
            ty: ColType::Text,
            required: true,
            nullable: false,
            default: Value::Null,
        };
        for raw in ["a\r\nb\rc\nd", "a\nb\nc\nd"] {
            assert_eq!(
                param_from_text(&def, Some(raw), &[], true),
                Ok(Value::text("a\nb\nc\nd"))
            );
            assert_eq!(
                param_from_json(&def, Some(&Json::Str(raw.into())), &[]),
                Ok(Value::text("a\nb\nc\nd"))
            );
        }
    }
}

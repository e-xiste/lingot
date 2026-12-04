//! Liaison des paramètres depuis leur forme texte (URL, formulaire) et
//! écriture des résultats en JSON.

use lingot_check::ir::*;
use lingot_store::value::{parse_text, write_text};
use lingot_syntax::diag::json_str;
use lingot_syntax::json::Json;

/// Paramètre manquant ou mal formé (`invalid_param`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadParam;

/// Valeur d'un paramètre à partir de son texte. `form` : une case à cocher
/// absente vaut `false`. `Err` : valeur mal formée ou paramètre manquant.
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
                Err(BadParam)
            }
        }
        Some("") => {
            if !def.required {
                // Champ vide : `null` pour un défaut `null`, sinon le défaut.
                Ok(def.default.clone())
            } else if def.ty == ColType::Text {
                Ok(Value::text(""))
            } else {
                Err(BadParam)
            }
        }
        Some(s) => parse_text(def.ty, s, enums).ok_or(BadParam),
    }
}

/// Valeur d'un paramètre à partir d'un corps JSON. Les types sont stricts :
/// nombre pour `id` et `int`, booléen pour `bool`, chaîne pour le reste.
pub fn param_from_json(def: &ParamDef, j: Option<&Json>, enums: &[Vec<String>]) -> Result<Value, BadParam> {
    match j {
        None | Some(Json::Null) => {
            if def.required {
                Err(BadParam)
            } else {
                Ok(def.default.clone())
            }
        }
        Some(Json::Bool(b)) if def.ty == ColType::Bool => Ok(Value::Bool(*b)),
        Some(Json::Num(n)) if matches!(def.ty, ColType::Id | ColType::Int) => {
            parse_text(def.ty, n, enums).ok_or(BadParam)
        }
        Some(Json::Str(s)) if !matches!(def.ty, ColType::Id | ColType::Int | ColType::Bool) => {
            parse_text(def.ty, s, enums).ok_or(BadParam)
        }
        _ => Err(BadParam),
    }
}

/// Écrit une valeur en JSON selon son type.
pub fn json_value(v: &Value, ty: &Ty, enums: &[Vec<String>], out: &mut String) {
    match (v, ty) {
        (Value::Null, _) => out.push_str("null"),
        (Value::List(rows), Ty::List(fields)) => json_rows(rows, fields, enums, out),
        (Value::Id(_) | Value::Int(_) | Value::Bool(_), Ty::Scalar(t)) => write_text(v, *t, enums, out),
        (_, Ty::Scalar(t)) => {
            let mut s = String::new();
            write_text(v, *t, enums, &mut s);
            out.push_str(&json_str(&s));
        }
        _ => out.push_str("null"),
    }
}

pub fn json_object(row: &[Value], fields: &[Field], enums: &[Vec<String>], out: &mut String) {
    out.push('{');
    for (i, (v, f)) in row.iter().zip(fields).enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&json_str(&f.name));
        out.push(':');
        json_value(v, &f.ty, enums, out);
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

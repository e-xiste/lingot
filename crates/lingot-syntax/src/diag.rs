//! Positions et diagnostics. Chaque erreur a un code stable, une position,
//! un message et une correction proposée (spécification, section 7).

/// Position dans une source : indice du fichier, ligne et colonne (base 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub struct Span {
    pub file: u32,
    pub line: u32,
    pub col: u32,
}

impl Span {
    pub fn new(file: u32, line: u32, col: u32) -> Self {
        Span { file, line, col }
    }
}

/// Une erreur du compilateur, telle qu'elle sort en JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
    pub fix: String,
}

impl Diagnostic {
    pub fn new(code: &'static str, file: &str, span: Span, message: impl Into<String>, fix: impl Into<String>) -> Self {
        Diagnostic {
            code,
            file: file.to_string(),
            line: span.line,
            column: span.col,
            message: message.into(),
            fix: fix.into(),
        }
    }

    /// Forme JSON de la spécification, section 7.
    pub fn to_json(&self) -> String {
        format!(
            "{{\"code\":{},\"file\":{},\"line\":{},\"column\":{},\"message\":{},\"fix\":{}}}",
            json_str(self.code),
            json_str(&self.file),
            self.line,
            self.column,
            json_str(&self.message),
            json_str(&self.fix)
        )
    }

    /// Forme lisible sur un terminal.
    pub fn to_text(&self) -> String {
        format!(
            "{}:{}:{}: error[{}]: {}\n  fix: {}",
            self.file, self.line, self.column, self.code, self.message, self.fix
        )
    }
}

/// Encode une chaîne JSON, guillemets compris.
pub fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Longueur au plus d'un morceau de source recopié dans un message.
pub const EXCERPT_MAX_CHARS: usize = 80;

/// Un morceau de source recopié dans un message, coupé à
/// [`EXCERPT_MAX_CHARS`] caractères (`…` à la coupe) : une ligne de
/// 500 000 caractères ne se recopie pas (après le rapport n° 43).
pub fn clip(s: &str) -> String {
    match s.char_indices().nth(EXCERPT_MAX_CHARS) {
        Some((at, _)) => format!("{}…", &s[..at]),
        None => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpts_are_clipped() {
        assert_eq!(clip("abc"), "abc");
        let long = "é".repeat(500_000);
        let c = clip(&long);
        assert_eq!(c.chars().count(), EXCERPT_MAX_CHARS + 1);
        assert!(c.ends_with('…'));
        assert_eq!(clip(&"x".repeat(EXCERPT_MAX_CHARS)), "x".repeat(EXCERPT_MAX_CHARS));
    }
}

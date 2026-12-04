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
    pub fn new(
        code: &'static str,
        file: &str,
        span: Span,
        message: impl Into<String>,
        fix: impl Into<String>,
    ) -> Self {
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

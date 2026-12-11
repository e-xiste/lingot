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

    /// Forme lisible sur un terminal. Un caractère de contrôle recopié de
    /// la source (`ESC`, `BEL`, `NUL`) est écrit `\u{1b}` : il ne change ni
    /// le titre ni l'écran du terminal (rapport n° 46, B5).
    pub fn to_text(&self) -> String {
        format!(
            "{}:{}:{}: error[{}]: {}\n  fix: {}",
            printable(&self.file),
            self.line,
            self.column,
            self.code,
            printable(&self.message),
            printable(&self.fix)
        )
    }
}

/// Une cause : la première erreur, et les autres positions où la même
/// erreur (même code, même message, même correction) se répète. Banc n° 1
/// (10 décembre 2026) : une faute recopiée dans 19 colonnes rendait 19
/// fois la même correction, 9 ko de sortie.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cause<'a> {
    pub first: &'a Diagnostic,
    /// (fichier, ligne, colonne) des répétitions, dans l'ordre.
    pub also: Vec<(&'a str, u32, u32)>,
}

/// Positions citées au plus par cause ; le reste est compté (`more`).
pub const ALSO_MAX: usize = 50;

/// Regroupe les erreurs identiques : une cause par (code, message,
/// correction), dans l'ordre de la première occurrence.
pub fn causes(errors: &[Diagnostic]) -> Vec<Cause<'_>> {
    let mut out: Vec<Cause> = Vec::new();
    let mut index: std::collections::HashMap<(&str, &str, &str), usize> = std::collections::HashMap::new();
    for e in errors {
        match index.get(&(e.code, e.message.as_str(), e.fix.as_str())) {
            // Rapport n° 61, m5 : la même erreur à la même position (un
            // gabarit inclus par trois pages est contrôlé trois fois) n'est
            // citée et comptée qu'une fois.
            Some(&i) => {
                let at = (e.file.as_str(), e.line, e.column);
                let first = out[i].first;
                if at != (first.file.as_str(), first.line, first.column) && !out[i].also.contains(&at) {
                    out[i].also.push(at);
                }
            }
            None => {
                index.insert((e.code, e.message.as_str(), e.fix.as_str()), out.len());
                out.push(Cause {
                    first: e,
                    also: Vec::new(),
                });
            }
        }
    }
    out
}

impl Cause<'_> {
    /// La forme JSON de l'erreur, suivie de `"also"` (les autres positions,
    /// [`ALSO_MAX`] au plus) et de `"more"` (celles qui ne sont pas citées)
    /// quand la cause se répète. Une cause seule a la forme de la
    /// spécification, sans champ de plus.
    pub fn to_json(&self) -> String {
        let mut out = self.first.to_json();
        if self.also.is_empty() {
            return out;
        }
        out.pop();
        let shown: Vec<String> = self
            .also
            .iter()
            .take(ALSO_MAX)
            .map(|(f, l, c)| format!("{{\"file\":{},\"line\":{l},\"column\":{c}}}", json_str(f)))
            .collect();
        out.push_str(&format!(",\"also\":[{}]", shown.join(",")));
        if self.also.len() > ALSO_MAX {
            out.push_str(&format!(",\"more\":{}", self.also.len() - ALSO_MAX));
        }
        out.push('}');
        out
    }

    /// Forme lisible : l'erreur, une ligne `also at:` pour les répétitions,
    /// la correction une fois.
    pub fn to_text(&self) -> String {
        let d = self.first;
        let mut out = format!(
            "{}:{}:{}: error[{}]: {}\n",
            printable(&d.file),
            d.line,
            d.column,
            d.code,
            printable(&d.message)
        );
        if !self.also.is_empty() {
            let shown: Vec<String> = self
                .also
                .iter()
                .take(ALSO_MAX)
                .map(|(f, l, c)| format!("{}:{l}:{c}", printable(f)))
                .collect();
            out.push_str(&format!("  also at: {}", shown.join(", ")));
            if self.also.len() > ALSO_MAX {
                out.push_str(&format!(", and {} more", self.also.len() - ALSO_MAX));
            }
            out.push('\n');
        }
        out.push_str(&format!("  fix: {}", printable(&d.fix)));
        out
    }
}

/// Nombre d'erreurs distinctes : une par position de chaque cause.
fn positions(causes: &[Cause<'_>]) -> usize {
    causes.iter().map(|c| 1 + c.also.len()).sum()
}

/// Toutes les erreurs en texte : une cause par paragraphe, puis le compte
/// (`20 error(s)`, ou `20 error(s), 2 cause(s)` quand des erreurs se
/// répètent).
pub fn errors_text(errors: &[Diagnostic]) -> String {
    let causes = causes(errors);
    let mut out = String::new();
    for c in &causes {
        out.push_str(&c.to_text());
        out.push_str("\n\n");
    }
    let total = positions(&causes);
    out.push_str(&format!("{total} error(s)"));
    if causes.len() != total {
        out.push_str(&format!(", {} cause(s)", causes.len()));
    }
    out
}

/// Toutes les erreurs en JSON : `{"ok":false,"total":N,"causes":C,
/// "errors":[...]}`. `total` compte les positions, `causes` les entrées de
/// `errors` avant la coupe à `max`.
pub fn errors_json(errors: &[Diagnostic], max: usize) -> String {
    let causes = causes(errors);
    let shown: Vec<String> = causes.iter().take(max).map(Cause::to_json).collect();
    format!(
        "{{\"ok\":{},\"total\":{},\"causes\":{},\"errors\":[{}]}}",
        errors.is_empty(),
        positions(&causes),
        causes.len(),
        shown.join(",")
    )
}

/// Le texte, caractères de contrôle échappés (`\u{1b}`), sauf le saut de
/// ligne et la tabulation.
pub fn printable(s: &str) -> String {
    let bad = |c: char| c.is_control() && c != '\n' && c != '\t';
    if !s.chars().any(bad) {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        if bad(c) {
            out.push_str(&format!("\\u{{{:x}}}", c as u32));
        } else {
            out.push(c);
        }
    }
    out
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
    fn control_characters_are_escaped_on_a_terminal() {
        let d = Diagnostic::new(
            "E0519",
            "t.html",
            Span::default(),
            "class `\u{1b}]0;pwned\u{7}\u{0}`",
            "x",
        );
        let text = d.to_text();
        assert!(!text.chars().any(|c| c.is_control() && c != '\n'), "{text:?}");
        assert!(text.contains("\\u{1b}]0;pwned\\u{7}\\u{0}"), "{text}");
    }

    #[test]
    fn identical_errors_are_one_cause() {
        let d = |line: u32, msg: &str| Diagnostic::new("E0219", "v.lingot", Span::new(0, line, 3), msg, "do this");
        let errs = vec![d(1, "a"), d(2, "b"), d(5, "a"), d(9, "a")];
        let cs = causes(&errs);
        assert_eq!(cs.len(), 2);
        assert_eq!(cs[0].also, vec![("v.lingot", 5, 3), ("v.lingot", 9, 3)]);
        assert!(cs[1].also.is_empty());
        // Une cause seule garde la forme de la spécification.
        assert_eq!(cs[1].to_json(), errs[1].to_json());
        assert_eq!(cs[1].to_text(), errs[1].to_text());
        assert_eq!(
            cs[0].to_text(),
            "v.lingot:1:3: error[E0219]: a\n  also at: v.lingot:5:3, v.lingot:9:3\n  fix: do this"
        );
        assert!(cs[0].to_json().ends_with(
            ",\"fix\":\"do this\",\"also\":[{\"file\":\"v.lingot\",\"line\":5,\"column\":3},{\"file\":\"v.lingot\",\"line\":9,\"column\":3}]}"
        ));
        let text = errors_text(&errs);
        assert_eq!(text.matches("fix: do this").count(), 2);
        assert!(text.ends_with("4 error(s), 2 cause(s)"), "{text}");
        assert!(errors_json(&errs, 1).starts_with("{\"ok\":false,\"total\":4,\"causes\":2,\"errors\":[{"));
        assert_eq!(
            errors_json(&[], 20),
            "{\"ok\":true,\"total\":0,\"causes\":0,\"errors\":[]}"
        );
        // Au-delà de ALSO_MAX positions : comptées.
        let many: Vec<Diagnostic> = (0..ALSO_MAX as u32 + 4).map(|i| d(i, "a")).collect();
        let c = &causes(&many)[0];
        assert!(c.to_json().ends_with(",\"more\":3}"), "{}", c.to_json());
        assert!(c.to_text().contains(", and 3 more\n"));
    }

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

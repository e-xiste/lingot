//! Analyse lexicale des fichiers `.lingot`.

use crate::diag::{Diagnostic, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    /// Mot : mot-clé ou identifiant. `text` est en minuscules ; `upper`
    /// indique que la source contenait une majuscule.
    Word {
        text: String,
        upper: bool,
    },
    /// Chaîne entre apostrophes simples.
    Str(String),
    /// Chaîne entre guillemets doubles (chemins et gabarits).
    DStr(String),
    Int(String),
    /// Littéral décimal `12.50` : des chiffres, un point, des chiffres.
    Dec(String),
    /// Paramètre `:nom`.
    Param(String),
    LParen,
    RParen,
    Comma,
    Semi,
    Dot,
    Colon,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// `=>`
    Arrow,
    Star,
    Minus,
    /// Autre opérateur : `+`, `/`, `%`, `||`, et ceux qui sont hors du
    /// langage (`!=`, `==`...).
    Other(String),
    Eof,
}

impl Tok {
    /// Texte montré dans un message d'erreur.
    pub fn show(&self) -> String {
        match self {
            Tok::Word { text, .. } => format!("`{text}`"),
            Tok::Str(s) => format!("string '{s}'"),
            Tok::DStr(s) => format!("string \"{s}\""),
            Tok::Int(s) | Tok::Dec(s) => format!("number {s}"),
            Tok::Param(s) => format!("`:{s}`"),
            Tok::LParen => "`(`".into(),
            Tok::RParen => "`)`".into(),
            Tok::Comma => "`,`".into(),
            Tok::Semi => "`;`".into(),
            Tok::Dot => "`.`".into(),
            Tok::Colon => "`:`".into(),
            Tok::Eq => "`=`".into(),
            Tok::Ne => "`<>`".into(),
            Tok::Lt => "`<`".into(),
            Tok::Le => "`<=`".into(),
            Tok::Gt => "`>`".into(),
            Tok::Ge => "`>=`".into(),
            Tok::Arrow => "`=>`".into(),
            Tok::Star => "`*`".into(),
            Tok::Minus => "`-`".into(),
            Tok::Other(s) => format!("`{s}`"),
            Tok::Eof => "end of file".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// Découpe une source en jetons. Les erreurs lexicales portent le code E0105.
pub fn lex(file: u32, file_name: &str, src: &str) -> (Vec<Token>, Vec<Diagnostic>) {
    let mut toks = Vec::new();
    let mut errs = Vec::new();
    let b = src.as_bytes();
    let mut i = 0;
    let mut line = 1u32;
    let mut col = 1u32;
    macro_rules! push {
        ($t:expr, $sp:expr) => {
            toks.push(Token { tok: $t, span: $sp })
        };
    }
    while i < b.len() {
        let c = b[i];
        let sp = Span::new(file, line, col);
        match c {
            b'\n' => {
                i += 1;
                line += 1;
                col = 1;
            }
            b' ' | b'\t' | b'\r' => {
                i += 1;
                col += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                errs.push(Diagnostic::new(
                    "E0105",
                    file_name,
                    Span::new(file, line, col),
                    "block comments `/* ... */` do not exist",
                    "use line comments: `-- text` up to the end of the line",
                ));
                let end = src[i + 2..].find("*/").map_or(b.len(), |e| i + 2 + e + 2);
                for &c in &b[i..end] {
                    if c == b'\n' {
                        line += 1;
                        col = 1;
                    } else {
                        col += 1;
                    }
                }
                i = end;
            }
            b'-' if b.get(i + 1) == Some(&b'-') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let s = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let raw = &src[s..i];
                col += (i - s) as u32;
                push!(
                    Tok::Word {
                        text: raw.to_ascii_lowercase(),
                        upper: raw.bytes().any(|x| x.is_ascii_uppercase()),
                    },
                    sp
                );
            }
            b'0'..=b'9' => {
                let s = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                // Un littéral décimal : des chiffres de part et d'autre du
                // point. `3.` et `.5` n'en sont pas.
                let mut decimal = false;
                if i < b.len() && b[i] == b'.' {
                    if b.get(i + 1).is_some_and(|x| x.is_ascii_digit()) {
                        decimal = true;
                        i += 1;
                        while i < b.len() && b[i].is_ascii_digit() {
                            i += 1;
                        }
                    } else {
                        errs.push(Diagnostic::new(
                            "E0105",
                            file_name,
                            sp,
                            format!("number `{}.` has no digit after the decimal point", &src[s..i]),
                            format!("write `{0}.0` for a decimal value, or `{0}` for an `int`", &src[s..i]),
                        ));
                        // Le point est lu avec le nombre : une seule erreur.
                        let text = src[s..i].to_string();
                        i += 1;
                        col += (i - s) as u32;
                        push!(Tok::Int(text), sp);
                        continue;
                    }
                }
                // Fin des chiffres : un exposant fautif n'entre pas dans le nombre.
                let digits_end = i;
                if matches!(b.get(i), Some(b'e' | b'E'))
                    && b.get(i + 1)
                        .is_some_and(|x| x.is_ascii_digit() || matches!(x, b'-' | b'+'))
                {
                    errs.push(Diagnostic::new(
                        "E0110",
                        file_name,
                        sp,
                        "floating-point numbers are not part of Lingot",
                        "write every digit: an `int` (`1000`) or an exact decimal (`0.001`, for a `decimal(3)` column); there is no exponent",
                    ));
                    while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'-' | b'+')) {
                        i += 1;
                    }
                }
                col += (i - s) as u32;
                let text = src[s..digits_end].to_string();
                push!(if decimal { Tok::Dec(text) } else { Tok::Int(text) }, sp);
            }
            b'\'' | b'"' => {
                let quote = c;
                let mut out = String::new();
                let mut j = i + 1;
                let mut closed = false;
                let mut c2 = col + 1;
                while j < b.len() {
                    if b[j] == quote {
                        if quote == b'\'' && b.get(j + 1) == Some(&b'\'') {
                            out.push('\'');
                            j += 2;
                            c2 += 2;
                            continue;
                        }
                        closed = true;
                        j += 1;
                        c2 += 1;
                        break;
                    }
                    if b[j] == b'\n' {
                        break;
                    }
                    let ch = src[j..].chars().next().unwrap();
                    out.push(ch);
                    j += ch.len_utf8();
                    c2 += 1;
                }
                if !closed {
                    errs.push(Diagnostic::new(
                        "E0105",
                        file_name,
                        sp,
                        "unterminated string",
                        if quote == b'\'' {
                            "close the string with `'` on the same line (write `''` for a quote inside a string; for a line break inside a text, join two strings with `chr(10)`: `'line 1' || chr(10) || 'line 2'`)"
                        } else {
                            "close the string with `\"` on the same line"
                        },
                    ));
                }
                i = j;
                col = c2;
                push!(if quote == b'\'' { Tok::Str(out) } else { Tok::DStr(out) }, sp);
            }
            b':' if b.get(i + 1) == Some(&b':') => {
                push!(Tok::Other("::".into()), sp);
                i += 2;
                col += 2;
            }
            b':' => {
                let s = i + 1;
                let mut j = s;
                while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    j += 1;
                }
                if j > s && !b[s].is_ascii_digit() {
                    let raw = &src[s..j];
                    if raw.bytes().any(|x| x.is_ascii_uppercase()) {
                        errs.push(Diagnostic::new(
                            "E0103",
                            file_name,
                            sp,
                            format!("parameter `:{raw}` must be lowercase"),
                            format!("write `:{}`", raw.to_ascii_lowercase()),
                        ));
                    }
                    push!(Tok::Param(raw.to_ascii_lowercase()), sp);
                    col += (j - i) as u32;
                    i = j;
                } else {
                    push!(Tok::Colon, sp);
                    i += 1;
                    col += 1;
                }
            }
            _ => {
                let two = if i + 1 < b.len() { &b[i..i + 2] } else { &b[i..i + 1] };
                let (tok, n) = match two {
                    b"<>" => (Tok::Ne, 2),
                    b"<=" => (Tok::Le, 2),
                    b">=" => (Tok::Ge, 2),
                    b"=>" => (Tok::Arrow, 2),
                    b"!=" => (Tok::Other("!=".into()), 2),
                    b"==" => (Tok::Other("==".into()), 2),
                    b"||" => (Tok::Other("||".into()), 2),
                    b"::" => (Tok::Other("::".into()), 2),
                    _ => match c {
                        b'(' => (Tok::LParen, 1),
                        b')' => (Tok::RParen, 1),
                        b',' => (Tok::Comma, 1),
                        b';' => (Tok::Semi, 1),
                        b'.' if b.get(i + 1).is_some_and(u8::is_ascii_digit)
                            && !(i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) =>
                        {
                            let mut j = i + 1;
                            while j < b.len() && b[j].is_ascii_digit() {
                                j += 1;
                            }
                            errs.push(Diagnostic::new(
                                "E0105",
                                file_name,
                                sp,
                                format!("number `{}` has no digit before the decimal point", &src[i..j]),
                                format!("write the leading zero: `0{}`", &src[i..j]),
                            ));
                            // Lu comme le nombre voulu : une seule erreur.
                            (Tok::Dec(format!("0{}", &src[i..j])), j - i)
                        }
                        b'.' => (Tok::Dot, 1),
                        b'=' => (Tok::Eq, 1),
                        b'<' => (Tok::Lt, 1),
                        b'>' => (Tok::Gt, 1),
                        b'*' => (Tok::Star, 1),
                        b'-' => (Tok::Minus, 1),
                        b'+' | b'/' | b'%' | b'|' | b'&' | b'!' | b'[' | b']' | b'{' | b'}' | b'?' | b'@' | b'#'
                        | b'$' | b'^' | b'~' | b'`' | b'\\' => (Tok::Other((c as char).to_string()), 1),
                        _ => {
                            let ch = src[i..].chars().next().unwrap();
                            errs.push(Diagnostic::new(
                                "E0105",
                                file_name,
                                sp,
                                format!("unexpected character `{ch}`"),
                                "remove it; identifiers use only `a-z`, `0-9` and `_`, text goes in single-quoted strings",
                            ));
                            i += ch.len_utf8();
                            col += 1;
                            continue;
                        }
                    },
                };
                push!(tok, sp);
                i += n;
                col += n as u32;
            }
        }
    }
    toks.push(Token {
        tok: Tok::Eof,
        span: Span::new(file, line, col),
    });
    (toks, errs)
}

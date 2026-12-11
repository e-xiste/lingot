// Garde du retrait des lignes de commentaire des scripts servis : ce
// fichier est inclus par `build.rs` (`include!`) et compilé avec les tests
// de la crate, qui l'éprouvent.

/// Où en est la lecture d'une ligne.
#[derive(Clone, Copy, PartialEq, Debug)]
enum In {
    /// Dans une chaîne `'...'` ou `"..."`.
    Str(char),
    /// Dans le texte d'un littéral de gabarit.
    Tpl,
    /// Dans le `${ ... }` d'un littéral de gabarit, à cette profondeur
    /// d'accolades.
    Expr(u32),
}

/// Ce qui reste ouvert à la fin de `line` : rien, si chaque chaîne, chaque
/// littéral de gabarit et chaque `${` s'y ferme. Rapport n° 62, m13 : un
/// gabarit imbriqué (un littéral dans le `${...}` d'un autre) et une chaîne
/// continuée par `\` passaient pour fermés. Une expression régulière qui
/// contient un guillemet seul est lue comme une chaîne ouverte : refusée,
/// du côté sûr.
fn open_at_end(line: &str) -> Option<In> {
    let mut stack: Vec<In> = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match stack.last().copied() {
            Some(In::Str(q)) => {
                if c == '\\' {
                    // `\` en fin de ligne : la chaîne continue, donc ouverte.
                    if chars.next().is_none() {
                        return Some(In::Str(q));
                    }
                } else if c == q {
                    stack.pop();
                }
            }
            Some(In::Tpl) => {
                if c == '\\' {
                    chars.next();
                } else if c == '`' {
                    stack.pop();
                } else if c == '$' && chars.peek() == Some(&'{') {
                    chars.next();
                    stack.push(In::Expr(0));
                }
            }
            code => match c {
                '"' | '\'' => stack.push(In::Str(c)),
                '`' => stack.push(In::Tpl),
                '{' => {
                    if let Some(In::Expr(d)) = stack.last_mut() {
                        *d += 1;
                    }
                }
                '}' => match code {
                    Some(In::Expr(0)) => {
                        stack.pop();
                    }
                    Some(In::Expr(_)) => {
                        if let Some(In::Expr(d)) = stack.last_mut() {
                            *d -= 1;
                        }
                    }
                    _ => {}
                },
                _ => {}
            },
        }
    }
    stack.last().copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_closes_on_its_line_is_closed() {
        for line in [
            "const a = `x ${b} y`;",
            "const a = `x ${`y ${c}`} z`;",
            "const a = `x ${f({ k: \"}\" })} z`;",
            "const s = \"it's\" + 'a \"b\"' + `c'd`;",
            "const s = 'a\\\\';",
            "const s = `a\\`b`;",
        ] {
            assert_eq!(open_at_end(line), None, "{line}");
        }
    }

    #[test]
    fn what_stays_open_is_seen() {
        // Les deux formes du rapport n° 62, m13.
        assert_eq!(open_at_end("const a = `x ${`y"), Some(In::Tpl));
        assert_eq!(open_at_end("const s = \"abc\\"), Some(In::Str('"')));
        assert_eq!(open_at_end("const a = `x"), Some(In::Tpl));
        assert_eq!(open_at_end("const a = `x ${b"), Some(In::Expr(0)));
        assert_eq!(open_at_end("const a = `x ${`y`"), Some(In::Expr(0)));
        assert_eq!(open_at_end("const r = /'/;"), Some(In::Str('\'')));
    }
}

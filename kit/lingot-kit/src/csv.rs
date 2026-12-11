//! CSV (RFC 4180): reading a file a user sent, writing one a spreadsheet
//! opens.

/// Reads CSV bytes: UTF-8 (a byte order mark is skipped), fields separated
/// by `sep`, quoted fields with `""` for a quote, separators and line breaks
/// allowed between quotes, CRLF or LF. An empty last line is not a row.
/// `None`: not UTF-8, or a quote left open.
pub fn parse(bytes: &[u8], sep: char) -> Option<Vec<Vec<String>>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    // The field started with a quote: text after the closing quote is kept
    // as is, and an empty quoted field still counts as a field.
    let mut was_quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => quoted = false,
                c => field.push(c),
            }
            continue;
        }
        match c {
            '"' if field.is_empty() && !was_quoted => {
                quoted = true;
                was_quoted = true;
            }
            c if c == sep => {
                row.push(std::mem::take(&mut field));
                was_quoted = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                was_quoted = false;
            }
            c => field.push(c),
        }
    }
    if quoted {
        return None;
    }
    if !field.is_empty() || !row.is_empty() || was_quoted {
        row.push(field);
        rows.push(row);
    }
    Some(rows)
}

/// The separator of a header line: `;` when it holds more of them than
/// commas (the form spreadsheets write in languages with a decimal comma).
pub fn separator(bytes: &[u8]) -> char {
    let line = bytes.split(|b| *b == b'\n').next().unwrap_or(&[]);
    let count = |c: u8| line.iter().filter(|b| **b == c).count();
    if count(b';') > count(b',') { ';' } else { ',' }
}

/// Writes CSV: a byte order mark (Excel then reads UTF-8), CRLF line ends,
/// quotes where needed. A text cell a spreadsheet would run as a formula
/// (it starts with `=`, `+`, `-`, `@`, a tab or a line break) is written as
/// text, behind an apostrophe; a cell that is a plain number is left alone.
/// A cell that holds a comma or a semicolon is always quoted, whichever
/// separator the writer uses: a spreadsheet set to the other one would
/// split it, and run what follows (`;=1`) as a formula.
pub struct Writer {
    out: String,
    sep: char,
    at_line_start: bool,
}

impl Writer {
    pub fn new(sep: char) -> Writer {
        Writer {
            out: String::from('\u{feff}'),
            sep,
            at_line_start: true,
        }
    }

    pub fn cell(&mut self, value: &str) -> &mut Writer {
        if !self.at_line_start {
            self.out.push(self.sep);
        }
        self.at_line_start = false;
        let first = value.trim_start().chars().next();
        let formula = matches!(value.chars().next(), Some('\t' | '\r' | '\n'))
            || (matches!(first, Some('=' | '+' | '-' | '@' | '＝' | '＋' | '－' | '＠')) && !is_number(value));
        let quote = formula || value.contains([self.sep, ',', ';', '"', '\r', '\n']);
        if !quote {
            self.out.push_str(value);
            return self;
        }
        self.out.push('"');
        if formula {
            self.out.push('\'');
        }
        for c in value.chars() {
            if c == '"' {
                self.out.push('"');
            }
            self.out.push(c);
        }
        self.out.push('"');
        self
    }

    pub fn end_row(&mut self) -> &mut Writer {
        self.out.push_str("\r\n");
        self.at_line_start = true;
        self
    }

    pub fn row<S: AsRef<str>>(&mut self, cells: impl IntoIterator<Item = S>) -> &mut Writer {
        for c in cells {
            self.cell(c.as_ref());
        }
        self.end_row()
    }

    pub fn finish(self) -> Vec<u8> {
        self.out.into_bytes()
    }
}

/// `-12.50`, `+3`, `1e9`: a number, not a formula.
fn is_number(s: &str) -> bool {
    let digits = s.trim_start_matches(['+', '-']);
    !digits.is_empty() && digits.len() + 1 >= s.len() && digits.parse::<f64>().is_ok_and(f64::is_finite)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_fields_and_line_ends_are_read() {
        let rows = parse(
            b"\xEF\xBB\xBFtitle,ref,price\r\n\"Mas, \"\"Le Clos\"\"\",P-1,129.90\nmulti,\"a\nb\",\"\"\n",
            ',',
        )
        .unwrap();
        assert_eq!(
            rows,
            vec![
                vec!["title", "ref", "price"],
                vec!["Mas, \"Le Clos\"", "P-1", "129.90"],
                vec!["multi", "a\nb", ""],
            ]
        );
        assert_eq!(parse(b"a,\"open", ','), None);
        assert_eq!(parse(b"\xff", ','), None);
        assert_eq!(parse(b"a;b\n1;2", ';').unwrap(), vec![vec!["a", "b"], vec!["1", "2"]]);
        assert_eq!(parse(b"", ',').unwrap(), Vec::<Vec<String>>::new());
    }

    #[test]
    fn the_separator_is_read_from_the_header() {
        assert_eq!(separator(b"a;b;c\n1,5;2;3"), ';');
        assert_eq!(separator(b"a,b\n"), ',');
    }

    /// Report 63, m10: a formula behind the other separator. Written with
    /// a comma, `;=1` went out bare: a spreadsheet that splits on `;` read
    /// an empty cell, then `=1`.
    #[test]
    fn a_cell_that_holds_the_other_separator_is_quoted() {
        let mut w = Writer::new(',');
        w.row([";=1", "a"]);
        let mut v = Writer::new(';');
        v.row(["a,=1", "b"]);
        assert_eq!(String::from_utf8(w.finish()).unwrap(), "\u{feff}\";=1\",a\r\n");
        assert_eq!(String::from_utf8(v.finish()).unwrap(), "\u{feff}\"a,=1\";b\r\n");
    }

    #[test]
    fn cells_are_quoted_and_formulas_neutralised() {
        let mut w = Writer::new(',');
        w.row(["id", "label"]);
        w.row(["1", "a,b \"c\""]);
        w.row(["-12.50", "=HYPERLINK(\"x\")"]);
        w.row(["+33 6", "\tx"]);
        assert_eq!(
            String::from_utf8(w.finish()).unwrap(),
            "\u{feff}id,label\r\n1,\"a,b \"\"c\"\"\"\r\n-12.50,\"'=HYPERLINK(\"\"x\"\")\"\r\n\"'+33 6\",\"'\tx\"\r\n"
        );
    }
}

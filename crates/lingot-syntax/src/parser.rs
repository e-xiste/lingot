//! Analyse syntaxique des fichiers `.lingot`, en descente récursive.
//!
//! Une seule façon d'écrire chaque chose : quand une forme SQL courante est
//! refusée, l'erreur nomme la forme admise.

use crate::ast::*;
use crate::diag::{Diagnostic, Span};
use crate::lexer::{Tok, Token, lex};

/// Mots qui ne peuvent jamais servir d'identifiant.
const RESERVED: &[&str] = &[
    "select", "from", "where", "join", "left", "on", "and", "or", "not", "is", "null", "in", "exists", "between", "as",
    "order", "group", "by", "limit", "true", "false", "insert", "update", "delete", "into", "values", "set", "session",
];

const DECL_KEYWORDS: &[&str] = &[
    "enum",
    "table",
    "predicate",
    "function",
    "layout",
    "view",
    "action",
    "policy",
    "page",
    "expose",
    "schedule",
    "download",
    "migrate",
    "effect",
    "extern",
    "columns",
    "create",
    "test",
];

struct Abort;
type PResult<T> = Result<T, Abort>;

struct Parser<'a> {
    toks: Vec<Token>,
    pos: usize,
    file: &'a str,
    errs: Vec<Diagnostic>,
    /// Profondeur d'imbrication des expressions en cours d'analyse.
    depth: usize,
    /// Opérateurs logiques lus dans la déclaration courante.
    terms: usize,
    /// Le prochain `select` est le corps d'une vue : seul lui peut être
    /// suivi de `scan (...)`. Consommé à l'entrée de `select`.
    view_body: bool,
    /// Le prochain `select` est celui d'un `array(...)` : seul lui admet
    /// `limit <expr> max n` et `offset`. Consommé à l'entrée de `select`.
    array_body: bool,
}

/// Imbrication maximale des expressions, et nombre maximal d'opérateurs
/// logiques par déclaration. Au-delà, E0106 : l'analyse et la vérification
/// sont récursives, et une source démesurée ne doit pas épuiser la pile.
const MAX_DEPTH: usize = 32;
const MAX_TERMS: usize = 1000;

/// Analyse un fichier `.lingot`. Rend les déclarations lues et les erreurs.
pub fn parse_source(file: u32, file_name: &str, src: &str) -> (Vec<Decl>, Vec<Diagnostic>) {
    let (decls, errs, _) = parse_source_full(file, file_name, src);
    (decls, errs)
}

/// Comme `parse_source`, et rend en plus les déclarations abandonnées sur
/// erreur : (mot-clé, nom). Le compilateur s'en sert pour ne pas signaler
/// « nom inconnu » sur une déclaration qui existe mais ne s'analyse pas.
pub fn parse_source_full(file: u32, file_name: &str, src: &str) -> (Vec<Decl>, Vec<Diagnostic>, Vec<(String, String)>) {
    let (toks, errs) = lex(file, file_name, src);
    let mut p = Parser {
        toks,
        pos: 0,
        file: file_name,
        errs,
        depth: 0,
        terms: 0,
        view_body: false,
        array_body: false,
    };
    let mut decls = Vec::new();
    let mut broken = Vec::new();
    while !matches!(p.peek(), Tok::Eof) {
        p.depth = 0;
        p.terms = 0;
        let word = |t: &Tok| match t {
            Tok::Word { text, .. } => text.clone(),
            _ => String::new(),
        };
        let head = (word(p.peek()), word(p.peek_at(1)));
        match p.decl() {
            Ok(d) => decls.push(d),
            Err(Abort) => {
                broken.push(head);
                p.recover()
            }
        }
    }
    (decls, p.errs, broken)
}

impl<'a> Parser<'a> {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }

    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }

    fn span(&self) -> Span {
        self.toks[self.pos].span
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), Tok::Word { text, .. } if text == kw)
    }

    fn is_kw_at(&self, n: usize, kw: &str) -> bool {
        matches!(self.peek_at(n), Tok::Word { text, .. } if text == kw)
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }

    fn fail<T>(&mut self, code: &'static str, span: Span, msg: String, fix: String) -> PResult<T> {
        self.errs.push(Diagnostic::new(code, self.file, span, msg, fix));
        Err(Abort)
    }

    /// Erreur E0101 sur le jeton courant.
    fn unexpected<T>(&mut self, expected: &str, fix: &str) -> PResult<T> {
        let span = self.span();
        let found = self.peek().show();
        self.fail(
            "E0101",
            span,
            format!("unexpected {found}, expected {expected}"),
            fix.to_string(),
        )
    }

    /// Un type : un mot, ou `decimal(s)`. Le nom rendu pour un décimal est
    /// `decimal(2)`, parenthèses comprises : l'échelle fait partie du type.
    fn type_name(&mut self, what: &str) -> PResult<Ident> {
        let mut ty = self.ident(what)?;
        if ty.name != "decimal" || !matches!(self.peek(), Tok::LParen) {
            return Ok(ty);
        }
        let fix = "write `decimal(s)` with `s` from 1 to 9, the number of digits after the point: `decimal(2)`";
        self.bump();
        let scale = match self.peek().clone() {
            Tok::Int(s) => s.parse::<u8>().ok().filter(|n| (1..=9).contains(n)),
            _ => None,
        };
        let Some(scale) = scale else {
            if matches!(self.peek(), Tok::Int(_)) && matches!(self.peek_at(1), Tok::RParen) {
                let (span, found) = (self.span(), self.peek().show());
                return self.fail(
                    "E0101",
                    span,
                    format!("{found} is not a scale of `decimal`"),
                    format!("{fix}; store a whole number in an `int`"),
                );
            }
            return self.unexpected("a number of decimals", fix);
        };
        self.bump();
        if matches!(self.peek(), Tok::Comma) {
            return self.unexpected(
                "`)`",
                "`decimal` takes one number, the digits after the point, and no precision: `decimal(2)`, not `decimal(10, 2)`",
            );
        }
        self.expect(Tok::RParen, fix)?;
        ty.name = format!("decimal({scale})");
        Ok(ty)
    }

    /// Littéral décimal : la valeur sans la virgule et le nombre de décimales.
    fn decimal(&mut self, text: &str, negative: bool, span: Span) -> PResult<ExprKind> {
        let shown = if negative { format!("-{text}") } else { text.to_string() };
        let (int, frac) = text.split_once('.').unwrap_or((text, ""));
        if frac.len() > 9 {
            return self.fail(
                "E0101",
                span,
                format!(
                    "number {shown} has {} digits after the point; a decimal has 9 at most",
                    frac.len()
                ),
                "write at most 9 digits after the point".into(),
            );
        }
        // Accumulé en négatif : la plus petite valeur se lit sans débordement.
        let mut n = Some(0i64);
        for c in int.bytes().chain(frac.bytes()) {
            n = n
                .and_then(|n| n.checked_mul(10))
                .and_then(|n| n.checked_sub(i64::from(c - b'0')));
        }
        match if negative { n } else { n.and_then(i64::checked_neg) } {
            Some(n) => Ok(ExprKind::Dec(n, frac.len() as u8)),
            None => self.fail(
                "E0101",
                span,
                format!("number {shown} does not fit in a decimal"),
                "a decimal is stored on 64 bits: use fewer digits".into(),
            ),
        }
    }

    /// Erreur E0110 : construction SQL hors du sous-ensemble.
    fn unsupported<T>(&mut self, what: &str, fix: &str) -> PResult<T> {
        let span = self.span();
        self.fail("E0110", span, format!("{what} is not part of Lingot"), fix.to_string())
    }

    fn expect(&mut self, t: Tok, fix: &str) -> PResult<Span> {
        if *self.peek() == t {
            Ok(self.bump().span)
        } else {
            let shown = t.show();
            self.unexpected(&shown, fix)
        }
    }

    fn expect_kw(&mut self, kw: &str, fix: &str) -> PResult<Span> {
        if self.is_kw(kw) {
            Ok(self.bump().span)
        } else {
            self.unexpected(&format!("`{kw}`"), fix)
        }
    }

    /// Lit un identifiant : minuscules, non réservé.
    fn ident(&mut self, what: &str) -> PResult<Ident> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Word { text, upper } => {
                if RESERVED.contains(&text.as_str()) {
                    return self.fail(
                        "E0101",
                        span,
                        format!("`{text}` is a reserved word and cannot be used as {what}"),
                        format!("choose another name, for example `{text}_`"),
                    );
                }
                if upper {
                    return self.fail(
                        "E0103",
                        span,
                        format!("identifier used as {what} must be lowercase"),
                        format!("write `{text}`"),
                    );
                }
                self.bump();
                Ok(Ident { name: text, span })
            }
            _ => self.unexpected(what, &format!("write {what} here (letters `a-z`, digits and `_`)")),
        }
    }

    /// Le nom d'un paramètre, déclaré ou donné en argument nommé : un mot
    /// réservé y est admis (`from date = null`, `from => :from`), la place
    /// suffit à le distinguer du mot-clé.
    fn param_name(&mut self, what: &str) -> PResult<Ident> {
        let span = self.span();
        match self.peek() {
            Tok::Word { text, upper: false } if RESERVED.contains(&text.as_str()) => {
                let name = text.clone();
                self.bump();
                Ok(Ident { name, span })
            }
            _ => self.ident(what),
        }
    }

    fn dstring(&mut self, what: &str) -> PResult<(String, Span)> {
        let span = self.span();
        match self.peek().clone() {
            Tok::DStr(s) => {
                self.bump();
                Ok((s, span))
            }
            Tok::Str(s) => self.fail(
                "E0101",
                span,
                format!("{what} must be written in double quotes"),
                format!("write \"{s}\""),
            ),
            _ => self.unexpected(what, &format!("write {what} in double quotes")),
        }
    }

    fn sstring(&mut self, what: &str) -> PResult<(String, Span)> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Str(s) => {
                self.bump();
                Ok((s, span))
            }
            Tok::DStr(s) => self.fail(
                "E0101",
                span,
                format!("{what} must be written in single quotes"),
                format!("write '{}'", s.replace('\'', "''")),
            ),
            _ => self.unexpected(what, &format!("write {what} in single quotes")),
        }
    }

    fn uint(&mut self, what: &str) -> PResult<(u64, Span)> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Int(s) => match s.parse::<u64>() {
                Ok(n) => {
                    self.bump();
                    Ok((n, span))
                }
                Err(_) => self.fail(
                    "E0101",
                    span,
                    format!("number {s} is too large"),
                    "use a smaller number".into(),
                ),
            },
            _ => self.unexpected(what, &format!("write {what} as a positive integer")),
        }
    }

    /// Après une erreur : saute jusqu'au `;` qui précède une déclaration.
    fn recover(&mut self) {
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Semi => {
                    self.bump();
                    let next_is_decl = match self.peek() {
                        Tok::Eof => true,
                        Tok::Word { text, .. } => DECL_KEYWORDS.contains(&text.as_str()),
                        _ => false,
                    };
                    if next_is_decl {
                        return;
                    }
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    /// Le texte source de jetons, tel qu'il se recopie dans une correction.
    fn text_of(&self, from: usize, to: usize) -> String {
        let mut out = String::new();
        let mut prev: Option<&Tok> = None;
        for t in &self.toks[from..to.min(self.toks.len())] {
            let piece = match &t.tok {
                Tok::Word { text, .. } => text.clone(),
                Tok::Str(s) => format!("'{}'", s.replace('\'', "''")),
                Tok::DStr(s) => format!("\"{s}\""),
                Tok::Int(s) | Tok::Dec(s) => s.clone(),
                Tok::Param(s) => format!(":{s}"),
                Tok::LParen => "(".into(),
                Tok::RParen => ")".into(),
                Tok::Comma => ",".into(),
                Tok::Semi => ";".into(),
                Tok::Dot => ".".into(),
                Tok::Colon => ":".into(),
                Tok::Eq => "=".into(),
                Tok::Ne => "<>".into(),
                Tok::Lt => "<".into(),
                Tok::Le => "<=".into(),
                Tok::Gt => ">".into(),
                Tok::Ge => ">=".into(),
                Tok::Arrow => "=>".into(),
                Tok::Star => "*".into(),
                Tok::Minus => "-".into(),
                Tok::Other(s) => s.clone(),
                Tok::Eof => break,
            };
            let glued = matches!(t.tok, Tok::RParen | Tok::Comma | Tok::Semi | Tok::Dot)
                || matches!(prev, Some(Tok::LParen | Tok::Dot))
                || (matches!(t.tok, Tok::LParen)
                    && matches!(prev, Some(Tok::Word { text, .. }) if !matches!(text.as_str(), "and" | "or" | "not" | "in" | "exists" | "unscoped" | "unguarded")));
            if prev.is_some() && !glued {
                out.push(' ');
            }
            out.push_str(&piece);
            prev = Some(&t.tok);
        }
        out
    }

    /// Rapport n° 70, A-m4 : `limit ...` écrit sur une page ou un
    /// téléchargement. Le débit est celui de la règle de la vue lue.
    fn limit_out_of_place<T>(&mut self, what: &str, view: Option<&str>) -> PResult<T> {
        let from = self.pos;
        let mut to = from + 1;
        while to < self.toks.len()
            && !matches!(self.toks[to].tok, Tok::Semi | Tok::Eof)
            && !matches!(&self.toks[to].tok, Tok::Word { text, .. } if matches!(text.as_str(), "render" | "layout" | "load" | "cache" | "sitemap"))
        {
            to += 1;
        }
        let written = self.text_of(from, to);
        let limit = if to - from >= 5 {
            written
        } else {
            "limit 60 per interval '1 minute'".to_string()
        };
        let v = view.unwrap_or("<view>");
        let span = self.span();
        self.fail(
            "E0101",
            span,
            format!("unexpected `limit`: a {what} declares no limit of its own"),
            format!(
                "remove it here and write it in the policy of the view the {what} reads, after the rule and before `unscoped`: `policy {v}: <rule of {v}> {limit};`; the {what} then answers 429 `rate_limited` with `Retry-After`"
            ),
        )
    }

    fn end_decl(&mut self, what: &str) -> PResult<()> {
        self.expect(Tok::Semi, &format!("end the {what} declaration with `;`"))
            .map(|_| ())
    }

    // ---- Déclarations ----

    fn decl(&mut self) -> PResult<Decl> {
        let word = match self.peek() {
            Tok::Word { text, .. } => text.clone(),
            _ => String::new(),
        };
        match word.as_str() {
            "enum" => self.enum_decl().map(Decl::Enum),
            "table" => self.table_decl().map(Decl::Table),
            "predicate" => self.predicate_decl(false).map(Decl::Predicate),
            "function" => self.predicate_decl(true).map(Decl::Predicate),
            "layout" => self.layout_decl().map(Decl::Layout),
            "view" => self.view_decl().map(Decl::View),
            "action" => self.action_decl().map(Decl::Action),
            "policy" => self.policy_decl().map(Decl::Policy),
            "page" => self.page_decl().map(Decl::Page),
            "expose" => self.expose_decl().map(Decl::Expose),
            "schedule" => self.schedule_decl().map(Decl::Schedule),
            "download" => self.download_decl().map(Decl::Download),
            "migrate" => self.migrate_decl().map(Decl::Migrate),
            "effect" => self.effect_decl().map(Decl::Effect),
            "extern" => self.extern_decl().map(Decl::Extern),
            "columns" => self.columns_decl().map(Decl::Columns),
            "test" => self.test_decl().map(Decl::Test),
            "create" => {
                let span = self.span();
                let next = match self.peek_at(1) {
                    Tok::Word { text, .. } => text.clone(),
                    _ => String::new(),
                };
                let (msg, fix) = match next.as_str() {
                    "index" | "unique" => (
                        "`create index` is not part of Lingot".to_string(),
                        "remove it: indexes are deduced by the compiler from views, actions and `unique` constraints".to_string(),
                    ),
                    "table" | "view" | "type" => (
                        format!("`create {next}` is written without `create`"),
                        if next == "type" {
                            "write `enum name ('a', 'b');`".to_string()
                        } else {
                            format!("write `{next} name ...` (remove `create`)")
                        },
                    ),
                    _ => (
                        "`create` is not part of Lingot".to_string(),
                        "declarations start with `enum`, `table`, `predicate`, `function`, `view`, `action`, `policy`, `page`, `layout`, `expose`, `schedule`, `download`, `effect` or `migrate`".to_string(),
                    ),
                };
                self.fail("E0102", span, msg, fix)
            }
            "with" => self.unsupported(
                "`with` (common table expression)",
                "write one `view` per query; share conditions with a `predicate`",
            ),
            "select" => self.unexpected(
                "a declaration",
                "wrap the query in a view: `view name(params) as select ...;`",
            ),
            "insert" | "update" | "delete" => self.unexpected(
                "a declaration",
                "wrap the write in an action: `action name(params) as begin ... end;`",
            ),
            _ => self.unexpected(
                "a declaration",
                "start with `enum`, `table`, `predicate`, `function`, `view`, `action`, `policy`, `page`, `layout`, `expose`, `schedule`, `download`, `effect` or `migrate`",
            ),
        }
    }

    fn enum_decl(&mut self) -> PResult<EnumDecl> {
        self.bump();
        let name = self.ident("an enum name")?;
        self.expect(Tok::LParen, "list the values: `enum name ('a', 'b');`")?;
        let mut values = Vec::new();
        loop {
            values.push(self.sstring("an enum value")?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "close the value list with `)`")?;
        self.end_decl("enum")?;
        Ok(EnumDecl { name, values })
    }

    fn table_decl(&mut self) -> PResult<TableDecl> {
        self.bump();
        let name = self.ident("a table name")?;
        self.expect(Tok::LParen, "list the columns: `table name (id id primary key, ...);`")?;
        let mut columns = Vec::new();
        let mut uniques = Vec::new();
        loop {
            if self.is_kw("unique") && matches!(self.peek_at(1), Tok::LParen) {
                let span = self.bump().span;
                self.bump();
                let mut cols = Vec::new();
                loop {
                    cols.push(self.ident("a column name")?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen, "close the column list with `)`")?;
                uniques.push(UniqueDecl { columns: cols, span });
            } else if self.is_kw("primary") || self.is_kw("foreign") || self.is_kw("constraint") {
                return self.unsupported(
                    "a table-level key constraint",
                    "the first column is `id id primary key`; write foreign keys on the column: `col id references t(id) on delete cascade`",
                );
            } else if self.is_kw("check") {
                return self.unsupported(
                    "a `check` table constraint",
                    "validate in actions: `check <condition> else 'code';`",
                );
            } else if self.is_kw("index") || self.is_kw("key") {
                return self.unsupported("an index declaration", "remove it: indexes are deduced by the compiler");
            } else {
                columns.push(self.column_decl()?);
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "separate columns with `,` and close the table with `)`")?;
        let history = if self.is_kw("with") {
            let span = self.bump().span;
            self.expect_kw(
                "history",
                "the only option of a table is `with history`: `table t (...) with history;`",
            )?;
            Some(span)
        } else {
            None
        };
        let keep = if history.is_some() && self.is_kw("keep") {
            Some(self.history_keep()?)
        } else {
            None
        };
        self.end_decl("table")?;
        Ok(TableDecl {
            name,
            columns,
            uniques,
            history,
            keep,
        })
    }

    /// `keep <n> <unité>` après `with history`. L'unité est lue comme un mot
    /// quelconque : `days` seule est admise, et le compilateur refuse les
    /// autres (E0224) avec la conversion en jours.
    fn history_keep(&mut self) -> PResult<HistoryKeep> {
        let span = self.bump().span;
        let fix = "write the retention in days: `table t (...) with history keep 90 days;`";
        let count = match self.peek().clone() {
            Tok::Int(n) => {
                self.bump();
                n
            }
            _ => return self.unexpected("a whole number of days", fix),
        };
        if !matches!(self.peek(), Tok::Word { .. }) {
            return self.unexpected("a unit (`days`)", fix);
        }
        let t = self.bump();
        let Tok::Word { text, .. } = t.tok else {
            return Err(Abort);
        };
        Ok(HistoryKeep {
            count,
            unit: Ident {
                name: text,
                span: t.span,
            },
            span,
        })
    }

    fn column_decl(&mut self) -> PResult<ColumnDecl> {
        let name = self.ident("a column name")?;
        let ty = self.type_name("a column type")?;
        if matches!(self.peek(), Tok::LParen) {
            return self.unsupported(
                "a type with a size",
                if matches!(ty.name.as_str(), "numeric" | "number" | "float" | "double" | "real" | "money") {
                    "use `decimal(s)`, an exact number with `s` digits after the point (1 to 9): `price decimal(2)`; or `int`"
                } else {
                    "use `text` (or `int`) and validate the size in actions: `check length(:p) between 1 and 200 else 'code';`"
                },
            );
        }
        let mut col = ColumnDecl {
            name,
            ty,
            primary_key: false,
            not_null: false,
            default: None,
            references: None,
            max_bytes: None,
        };
        loop {
            if self.is_kw("max_bytes") {
                let at = self.span();
                self.bump();
                let (n, _) = self.uint("a number of bytes")?;
                // Rapport n° 67 (m5) : écrit deux fois, le dernier gagnait.
                if col.max_bytes.is_some() {
                    return self.fail(
                        "E0209",
                        at,
                        format!("`max_bytes` is written twice on column `{}`", col.name.name),
                        "keep one `max_bytes <n>`: the size the column keeps at most".into(),
                    );
                }
                col.max_bytes = Some((n, at));
            } else if self.is_kw("primary") {
                self.bump();
                self.expect_kw("key", "write `primary key`")?;
                col.primary_key = true;
            } else if self.is_kw("not") {
                self.bump();
                self.expect_kw("null", "write `not null`")?;
                col.not_null = true;
            } else if self.is_kw("null") {
                return self.unexpected(
                    "a column constraint",
                    "remove `null`: a column is nullable unless it says `not null`",
                );
            } else if self.is_kw("default") {
                self.bump();
                col.default = Some(self.primary()?);
            } else if self.is_kw("references") {
                self.bump();
                let table = self.ident("a table name")?;
                self.expect(Tok::LParen, "name the referenced column: `references t(id)`")?;
                let column = self.ident("a column name")?;
                self.expect(Tok::RParen, "close with `)`")?;
                let fix =
                    "write `on delete cascade`, `on delete restrict` or `on delete set null` after `references t(id)`";
                self.expect_kw("on", fix)?;
                self.expect_kw("delete", fix)?;
                let (cascade, set_null) = if self.eat_kw("cascade") {
                    (true, false)
                } else if self.eat_kw("restrict") {
                    (false, false)
                } else if self.eat_kw("set") {
                    self.expect_kw("null", fix)?;
                    (false, true)
                } else {
                    return self.unexpected("`cascade`, `restrict` or `set null`", fix);
                };
                col.references = Some(Reference {
                    table,
                    column,
                    cascade,
                    set_null,
                });
            } else if self.is_kw("unique") {
                let n = col.name.name.clone();
                return self.unexpected(
                    "a column constraint",
                    &format!("write the constraint at table level: `unique ({n})`"),
                );
            } else if self.is_kw("check") {
                return self.unsupported(
                    "a `check` column constraint",
                    "validate in actions: `check <condition> else 'code';`",
                );
            } else if self.is_kw("auto_increment") || self.is_kw("autoincrement") || self.is_kw("generated") {
                return self.unsupported(
                    "an auto-increment clause",
                    "remove it: the `id` column is assigned by Lingot",
                );
            } else {
                break;
            }
        }
        Ok(col)
    }

    /// `limit_ok` : la liste est celle d'une page, qui peut déclarer un
    /// paramètre `limit` pour le passer à une vue `page n max m`.
    fn params(&mut self) -> PResult<Vec<Param>> {
        self.expect(Tok::LParen, "write the parameter list, `()` when there is none")?;
        let mut out = Vec::new();
        if self.eat(&Tok::RParen) {
            return Ok(out);
        }
        loop {
            if let Tok::Param(p) = self.peek().clone() {
                return self.unexpected(
                    "a parameter name",
                    &format!("declare the parameter without `:` : `{p} <type>`"),
                );
            }
            // Un mot réservé n'est un nom de paramètre que suivi de son
            // type : `(from date)`. Sinon l'erreur reste sur ce mot.
            let name = if matches!(self.peek_at(1), Tok::Word { text, .. } if !RESERVED.contains(&text.as_str())) {
                self.param_name("a parameter name")?
            } else {
                self.ident("a parameter name")?
            };
            let ty = self.type_name("a parameter type")?;
            // `photo file as image(1600)` : l'image reçue est réduite pour
            // tenir dans un carré de 1600 px.
            let image = if self.is_kw("as") {
                Some(self.image_bound(&ty)?)
            } else {
                None
            };
            let mut absent = None;
            let default = if self.eat(&Tok::Eq) {
                if self.is_kw("absent") {
                    absent = Some(self.bump().span);
                    None
                } else {
                    Some(self.primary()?)
                }
            } else if self.is_kw("default") {
                return self.unexpected("`,` or `)`", "write the default with `=`: `name type = value`");
            } else {
                None
            };
            // `else 'code'` : le code qu'une page lit dans `request.error`
            // quand la valeur reçue est mal formée.
            let else_code = if self.eat_kw("else") {
                Some(self.sstring("an error code")?)
            } else {
                None
            };
            out.push(Param {
                name,
                ty,
                image,
                default,
                absent,
                else_code,
            });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "separate parameters with `,` and close the list with `)`")?;
        Ok(out)
    }

    /// `as image(n)` après le type `file` d'un paramètre : le côté du carré
    /// dans lequel l'image reçue est réduite, de 16 à 4096 px.
    fn image_bound(&mut self, ty: &Ident) -> PResult<(u32, Span)> {
        let fix = "write `as image(n)` after `file`, `n` from 16 to 4096, the side in pixels of the square the image is reduced to fit: `photo file as image(1600) = null`";
        let at = self.bump().span;
        if ty.name != "file" {
            return self.fail(
                "E0101",
                at,
                format!("`as image` follows a `file` parameter, not a `{}`", ty.name),
                fix.to_string(),
            );
        }
        if !self.is_kw("image") {
            return self.unexpected("`image(n)`", fix);
        }
        self.bump();
        self.expect(Tok::LParen, fix)?;
        let span = self.span();
        let side = match self.peek().clone() {
            Tok::Int(s) => s.parse::<u32>().ok().filter(|n| (16..=4096).contains(n)),
            _ => None,
        };
        let Some(side) = side else {
            if matches!(self.peek(), Tok::Int(_)) {
                let found = self.peek().show();
                return self.fail(
                    "E0101",
                    span,
                    format!("{found} is not a side for `as image`"),
                    fix.to_string(),
                );
            }
            return self.unexpected("a side in pixels", fix);
        };
        self.bump();
        self.expect(Tok::RParen, fix)?;
        Ok((side, span))
    }

    fn predicate_decl(&mut self, value: bool) -> PResult<PredicateDecl> {
        self.bump();
        let name = self.ident(if value { "a function name" } else { "a predicate name" })?;
        let params = self.params()?;
        self.expect_kw(
            "as",
            if value {
                "write `function name(params) as <expression>;`"
            } else {
                "write `predicate name(params) as <boolean expression>;`"
            },
        )?;
        if self.is_kw("check") {
            return self.unexpected(
                "a condition",
                "a predicate is one condition and has no `check`: write `check <condition> else 'code'` in the view (before its `select`) or in the action that calls the predicate",
            );
        }
        let body = self.expr()?;
        self.end_decl(if value { "function" } else { "predicate" })?;
        Ok(PredicateDecl {
            name,
            params,
            body,
            value,
        })
    }

    /// `columns nom(a, b) as <colonnes>;`
    fn columns_decl(&mut self) -> PResult<ColumnsDecl> {
        let form = "write `columns name(p, a) as p.id, p.title, a.name as author;`: the names in parentheses are the table aliases the columns read, and a view takes them with `select name(p, a), ... from posts p join authors a ...`";
        self.bump();
        let name = self.ident("a name for the columns")?;
        self.expect(Tok::LParen, form)?;
        let mut aliases: Vec<Ident> = Vec::new();
        loop {
            let a = self.ident("a table alias")?;
            if matches!(self.peek(), Tok::Word { .. }) {
                // `columns c(p posts)` ou `(p id)` : ni table ni type.
                return self.unexpected("`,` or `)`", form);
            }
            aliases.push(a);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, form)?;
        self.expect_kw("as", form)?;
        if self.is_kw("select") {
            return self.unexpected("a column", form);
        }
        let items = self.select_items(false)?;
        self.end_decl("columns")?;
        Ok(ColumnsDecl { name, aliases, items })
    }

    fn view_decl(&mut self) -> PResult<ViewDecl> {
        self.bump();
        let name = self.ident("a view name")?;
        let params = self.params()?;
        let mut returns_one = false;
        if self.eat_kw("returns") {
            self.expect_kw("one", "write `returns one` (the only form) or remove `returns`")?;
            returns_one = true;
        }
        self.expect_kw("as", "write `view name(params) [returns one] as select ...;`")?;
        // Conditions d'entrée : `check ... else 'code' [status n]`, sans `;`.
        let mut checks = Vec::new();
        while self.is_kw("check") {
            let span = self.span();
            let (cond, code, status) =
                self.check_clause("write `check <condition> else 'error_code'` before the `select` of the view")?;
            if matches!(self.peek(), Tok::Semi) {
                return self.unexpected(
                    "`check` or `select`",
                    "the `check` of a view takes no `;`: write the next `check` or the `select` right after it, `view v(...) as check <condition> else 'code' select ...;`",
                );
            }
            checks.push(ViewCheck {
                cond,
                code,
                status,
                span,
            });
        }
        if !self.is_kw("select") {
            return self.unexpected(
                "`select`",
                "a view body is a single `select`, after its `check <condition> else 'code'` lines if any",
            );
        }
        self.view_body = true;
        let select = self.select()?;
        self.no_batches("a view")?;
        let mut page_max = None;
        let page = if self.eat_kw("page") {
            let n = self.uint("a page size")?;
            if self.eat_kw("max") {
                page_max = Some(self.uint("a maximum page size")?);
            }
            Some(n)
        } else {
            None
        };
        if self.is_kw("limit") {
            return self.unexpected("`;`", "a view has either `limit n` or `page n`, not both");
        }
        // `numbered k` (issue #4) : sauter à la page N, N ≤ k.
        let mut numbered = None;
        if page.is_some() && self.eat_kw("numbered") {
            numbered = Some(self.uint("a highest page number")?);
            // Rapport n° 83, m2 : `max` avant `numbered`.
            if self.is_kw("max") {
                return self.unexpected(
                    "`;`",
                    "`max m` comes before `numbered k`: write `page 20 max 100 numbered 50`",
                );
            }
        } else if self.is_kw("numbered") {
            return self.unexpected(
                "`;`",
                "`numbered k` follows a page size only: end the view with `page 20 numbered 50` to let the caller jump to pages 1 to 50 by `page`",
            );
        }
        if self.is_kw("max") {
            return self.unexpected(
                "`;`",
                "`max` follows a page size only: end the view with `page 50 max 100` to let the caller choose a page size up to 100 by `limit`; `limit n` is a fixed bound",
            );
        }
        // `sort (a, b)` : colonnes triables par l'appelant (tranche 3).
        let mut sort = Vec::new();
        if self.is_kw("sort") && matches!(self.peek_at(1), Tok::LParen) {
            self.bump();
            self.bump();
            let form = "write `sort (<column>, ...)` with names of projected columns, after `page n` or `limit n`: `... order by p.name, p.id page 20 sort (name, city);`";
            loop {
                sort.push(self.ident("a projected column name")?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, form)?;
            if self.is_kw("page") || self.is_kw("limit") || self.is_kw("sort") {
                return self.unexpected(
                    "`;` or `scan (...)`",
                    "`sort (...)` follows `page n` or `limit n`, once: `... page 20 sort (name, city) scan (people);`",
                );
            }
        }
        let mut scan = Vec::new();
        if self.is_kw("scan") && matches!(self.peek_at(1), Tok::LParen) {
            self.bump();
            self.bump();
            let form = "write `scan (<table>)` with the name of the view's first table, last in the view: `... limit 200 scan (services);`";
            loop {
                scan.push(self.ident("a table name")?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, form)?;
            if self.is_kw("page") || self.is_kw("limit") || self.is_kw("sort") {
                return self.unexpected(
                    "`;`",
                    "`scan (...)` comes last: `... order by s.name, s.id limit 200 sort (name) scan (services);`",
                );
            }
        }
        // Rapport n° 83, m2 : `numbered` après `sort` ou `scan`.
        if self.is_kw("numbered") {
            return self.unexpected(
                "`;`",
                "`numbered k` comes right after `page n [max m]`, before `sort (...)` and `scan (...)`: `... page 20 max 100 numbered 50 sort (name) scan (places);`",
            );
        }
        self.end_decl("view")?;
        Ok(ViewDecl {
            name,
            params,
            returns_one,
            checks,
            select,
            page,
            page_max,
            numbered,
            scan,
            sort,
        })
    }

    /// `check <cond> else '<code>' [status n]`, d'une action ou d'une vue ;
    /// le mot `check` est le jeton courant.
    #[allow(clippy::type_complexity)]
    fn check_clause(&mut self, form: &str) -> PResult<(Expr, String, Option<(u16, Span)>)> {
        self.bump();
        let cond = self.expr()?;
        self.expect_kw("else", form)?;
        let (code, _) = self.sstring("an error code")?;
        let status = if self.eat_kw("status") {
            let (n, sp) = self.uint("an HTTP status")?;
            if ![400, 403, 404, 409, 422].contains(&n) {
                return self.fail(
                    "E0101",
                    sp,
                    format!("status {n} is not a status a `check` can give"),
                    "use one of 400 (the default), 403, 404, 409 or 422, for example `check <condition> else 'slot_taken' status 409;`".into(),
                );
            }
            Some((n as u16, sp))
        } else {
            None
        };
        Ok((cond, code, status))
    }

    fn action_decl(&mut self) -> PResult<ActionDecl> {
        self.bump();
        let name = self.ident("an action name")?;
        let params = self.params()?;
        self.expect_kw("as", "write `action name(params) as begin ... end;`")?;
        self.expect_kw("begin", "write `action name(params) as begin ... end;`")?;
        let mut body = Vec::new();
        while !self.is_kw("end") {
            if matches!(self.peek(), Tok::Eof) {
                return self.unexpected("`end`", "close the action body with `end;`");
            }
            body.push(self.stmt()?);
        }
        self.bump();
        self.end_decl("action")?;
        Ok(ActionDecl { name, params, body })
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let span = self.span();
        let word = match self.peek() {
            Tok::Word { text, .. } => text.clone(),
            _ => String::new(),
        };
        let stmt = match word.as_str() {
            "check" => {
                let (cond, code, status) = self.check_clause("write `check <condition> else 'error_code';`")?;
                Stmt::Check {
                    cond,
                    code,
                    status,
                    span,
                }
            }
            "let" => {
                self.bump();
                let name = self.ident("a variable name")?;
                self.expect(
                    Tok::Eq,
                    "write `let name = insert into ... returning col;`, `let name = select <expr> from ... where ...;` or `let n = update ...;` (`let n = insert ...;` and `let n = delete ...;` count rows too)",
                )?;
                if self.is_kw("select") {
                    let select = Box::new(self.select()?);
                    if self.is_kw("page") {
                        return self.unsupported(
                            "`page` in a `let`",
                            "a `let` reads one value: select one aggregate (`select count(*) from t x where ...`), or one row by `x.id = <value>`",
                        );
                    }
                    self.no_batches("a `let`")?;
                    self.expect(Tok::Semi, "end each statement with `;`")?;
                    return Ok(Stmt::Let { name, select, span });
                }
                if self.is_kw("update") {
                    return self.update_stmt(span, Some(name));
                }
                if self.is_kw("delete") {
                    return self.delete_stmt(span, Some(name));
                }
                if !self.is_kw("insert") {
                    if matches!(self.peek(), Tok::LParen) && self.is_kw_at(1, "select") {
                        return self.unsupported(
                            "`let` with a subquery in parentheses",
                            "write the query without parentheses: `let name = select <expr> from t x where x.id = <value>;`; `let` also captures a generated value, `let name = insert into t (...) values (...) returning id;`, counts the rows written, `let n = update t set ... where ...;`, or computes, `let name = <expression>;`",
                        );
                    }
                    // Une valeur calculée, ou un appel `random_token()`,
                    // `auth_signup(...)`, `auth_login(...)`.
                    let expr = self.expr()?;
                    self.expect(
                        Tok::Semi,
                        "end each statement with `;`: `let name = <expression>;`, `let name = insert into t (...) values (...) returning id;`, `let name = select <expr> from t x where x.id = <value>;`, `let n = update t set ... where ...;` or `let n = delete from t where ...;`",
                    )?;
                    return Ok(Stmt::LetExpr { name, expr, span });
                }
                // Avec `returning` : la valeur d'une colonne de la ligne
                // créée. Sans (11 décembre 2026) : le nombre de lignes
                // écrites, comme `let n = update` et `let n = delete`.
                let mut ins = self.insert()?;
                ins.let_name = Some(name);
                Stmt::Insert(ins)
            }
            "insert" => {
                let ins = self.insert()?;
                if ins.returning.is_some() {
                    return self.fail(
                        "E0101",
                        span,
                        "`returning` is only allowed in a `let`".into(),
                        "write `let name = insert into ... returning col;` or remove `returning`".into(),
                    );
                }
                Stmt::Insert(ins)
            }
            "update" => return self.update_stmt(span, None),
            "delete" => return self.delete_stmt(span, None),
            "return" => {
                self.bump();
                let mut items = Vec::new();
                loop {
                    let expr = self.expr()?;
                    self.expect_kw("as", "name each returned value: `return :task_id as id;`")?;
                    let alias = self.ident("a result name")?;
                    if matches!(self.peek(), Tok::Dot) {
                        return self.fail(
                            "E0220",
                            alias.span,
                            format!("`return` gives flat values: `as {}.<key>` is not allowed here", alias.name),
                            format!("name the value with one word: `return ... as {}_id;`; only the select list of a view builds a nested object with `as object.key`", alias.name),
                        );
                    }
                    items.push(SelectItem {
                        expr,
                        alias: Some(alias),
                        object: None,
                    });
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                Stmt::Return { items, span }
            }
            "perform" => {
                self.bump();
                let fix = "write `perform effect_name(param => value, ...);`: arguments are always named";
                let effect = self.ident("an effect name")?;
                let args = self.named_exprs(fix)?;
                Stmt::Perform { effect, args, span }
            }
            "select" => {
                return self.unsupported(
                    "a bare `select` statement in an action",
                    "name the value it reads: `let n = select count(*) from t x where ...;` then `:n`; or use `check exists (select ...) else 'code';` to validate, `insert into t (...) select ...;` to copy rows",
                );
            }
            "if" | "case" | "while" | "for" => {
                return self.unsupported(
                    "control flow in an action",
                    "use `check <condition> else 'code';` to stop, `where` conditions to restrict writes, and the expression `case when <condition> then <value> else <value> end` to choose a value",
                );
            }
            w if w.starts_with("auth_") && matches!(self.peek_at(1), Tok::LParen) => {
                let name = Ident {
                    name: word.clone(),
                    span,
                };
                self.bump();
                self.bump();
                let mut args = Vec::new();
                if !matches!(self.peek(), Tok::RParen) {
                    loop {
                        args.push(self.expr()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                }
                self.expect(Tok::RParen, "close the argument list with `)`")?;
                Stmt::Call { name, args, span }
            }
            _ => {
                return self.unexpected(
                    "an action statement",
                    "statements are `check`, `let`, `insert`, `update`, `delete`, `perform`, `auth_set_password(...)`, `auth_revoke_tokens(...)`, `return`; close the body with `end;`",
                );
            }
        };
        self.expect(Tok::Semi, "end each statement with `;`")?;
        Ok(stmt)
    }

    /// `update t set c = v, ... [where <cond>];`. Sans `where`, toutes les
    /// lignes : le vérificateur ne l'admet que dans une unité `operator`.
    fn update_stmt(&mut self, span: Span, let_name: Option<Ident>) -> PResult<Stmt> {
        self.bump();
        let table = self.ident("a table name")?;
        self.expect_kw("set", "write `update t set col = value where <condition>;`")?;
        let mut sets = Vec::new();
        loop {
            let col = self.ident("a column name")?;
            self.expect(Tok::Eq, "write `col = value`")?;
            sets.push((col, self.expr()?));
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        let cond = self.write_cond("an update must say which rows it changes: add `where <condition>`")?;
        let batches = self.in_batches()?;
        self.expect(Tok::Semi, "end each statement with `;`")?;
        Ok(Stmt::Update {
            table,
            sets,
            cond,
            let_name,
            batches,
            span,
        })
    }

    fn delete_stmt(&mut self, span: Span, let_name: Option<Ident>) -> PResult<Stmt> {
        self.bump();
        self.expect_kw("from", "write `delete from t where <condition>;`")?;
        let table = self.ident("a table name")?;
        let cond = self.write_cond("a delete must say which rows it removes: add `where <condition>`")?;
        let batches = self.in_batches()?;
        self.expect(Tok::Semi, "end each statement with `;`")?;
        Ok(Stmt::Delete {
            table,
            cond,
            let_name,
            batches,
            span,
        })
    }

    /// `in batches`, à la fin d'un `insert ... select`, d'un `update` ou d'un
    /// `delete` : rend sa position, ou `None` s'il n'est pas écrit.
    fn in_batches(&mut self) -> PResult<Option<Span>> {
        if !(self.is_kw("in") && self.is_kw_at(1, "batches")) {
            return Ok(None);
        }
        let span = self.span();
        self.bump();
        self.bump();
        if self.is_kw("on") {
            return self.unexpected(
                "`;`",
                "`in batches` comes last: `insert into t (...) select ... on conflict do nothing in batches;`",
            );
        }
        Ok(Some(span))
    }

    /// `in batches` là où il n'a pas de sens : une vue, un `let ... = select`.
    fn no_batches(&mut self, what: &str) -> PResult<()> {
        if self.is_kw("in") && self.is_kw_at(1, "batches") {
            let span = self.span();
            return self.fail(
                "E0901",
                span,
                format!("`in batches` cannot end {what}"),
                "`in batches` ends an `insert ... select`, an `update` or a `delete` of an action, to run it after the action commits: `delete from t where parent_id = :id in batches;`; remove it here".into(),
            );
        }
        Ok(())
    }

    /// Le `where` d'une écriture, ou rien juste avant le `;`.
    fn write_cond(&mut self, fix: &str) -> PResult<Option<Expr>> {
        if self.eat_kw("where") {
            let cond = self.expr()?;
            self.no_scan("a write")?;
            return Ok(Some(cond));
        }
        if matches!(self.peek(), Tok::Semi) {
            return Ok(None);
        }
        self.unexpected("`where`", fix)
    }

    fn insert(&mut self) -> PResult<Insert> {
        let span = self.bump().span;
        self.expect_kw("into", "write `insert into t (cols) values (...)`")?;
        let table = self.ident("a table name")?;
        self.expect(Tok::LParen, "list the columns: `insert into t (a, b) values (...)`")?;
        let mut columns = Vec::new();
        loop {
            columns.push(self.ident("a column name")?);
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "close the column list with `)`")?;
        let source = if self.eat_kw("values") {
            self.expect(Tok::LParen, "write `values (a, b)`")?;
            let mut vals = Vec::new();
            loop {
                vals.push(self.expr()?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, "close the value list with `)`")?;
            if matches!(self.peek(), Tok::Comma) {
                return self.unsupported(
                    "an insert with several rows",
                    "write one `insert` per row, or `insert into t (...) select ...`",
                );
            }
            InsertSource::Values(vals)
        } else if self.is_kw("select") {
            InsertSource::Select(Box::new(self.select()?))
        } else {
            return self.unexpected("`values` or `select`", "write `values (...)` or `select ...`");
        };
        let mut on_conflict_nothing = false;
        let mut upsert = None;
        if self.is_kw("on") {
            let span = self.bump().span;
            let fix = "write `on conflict do nothing`, or `on conflict (a, b) do update set c = excluded.c` naming the columns of a `unique` constraint";
            self.expect_kw("conflict", fix)?;
            let mut target = Vec::new();
            if self.eat(&Tok::LParen) {
                loop {
                    target.push(self.ident("a column name")?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen, "close the conflict target with `)`")?;
            }
            self.expect_kw("do", fix)?;
            if self.is_kw("update") {
                if target.is_empty() {
                    return self.unsupported(
                        "`on conflict do update` without a conflict target",
                        "name the columns of a `unique` constraint: `on conflict (a, b) do update set c = excluded.c`; or write `on conflict do nothing` to skip the row",
                    );
                }
                self.bump();
                self.expect_kw("set", "write `on conflict (a) do update set c = excluded.c`")?;
                let mut sets = Vec::new();
                loop {
                    let col = self.ident("a column name")?;
                    self.expect(Tok::Eq, "write `col = excluded.col`")?;
                    sets.push((col, self.expr()?));
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                let cond = if self.eat_kw("where") { Some(self.expr()?) } else { None };
                upsert = Some(Upsert {
                    target,
                    sets,
                    cond,
                    span,
                });
            } else {
                if !target.is_empty() {
                    return self.unsupported(
                        "a conflict target with `do nothing`",
                        "write `on conflict do nothing`: a conflict on any `unique` constraint skips the row",
                    );
                }
                self.expect_kw("nothing", fix)?;
                on_conflict_nothing = true;
            }
        }
        let mut batches = self.in_batches()?;
        let returning = if self.eat_kw("returning") {
            Some(self.ident("a column name")?)
        } else {
            None
        };
        if batches.is_none() {
            batches = self.in_batches()?;
        }
        Ok(Insert {
            table,
            columns,
            source,
            on_conflict_nothing,
            upsert,
            let_name: None,
            returning,
            batches,
            span,
        })
    }

    fn policy_decl(&mut self) -> PResult<PolicyDecl> {
        self.bump();
        let target = self.ident("a view or action name")?;
        self.expect(
            Tok::Colon,
            "write `policy name: public | authenticated | operator | <boolean expression>;`",
        )?;
        let rule_from = self.pos;
        if (self.is_kw("public") || self.is_kw("authenticated") || self.is_kw("operator"))
            && !matches!(self.peek_at(1), Tok::Semi | Tok::Dot | Tok::LParen)
            && !self.is_kw_at(1, "unscoped")
            && !self.is_kw_at(1, "unguarded")
            && !self.is_kw_at(1, "limit")
            && !self.is_kw_at(1, "else")
        {
            self.bump();
            return self.unexpected(
                "`;`",
                "`public`, `authenticated` and `operator` stand alone: write `policy name: public;`, `policy name: authenticated;`, `policy name: operator;`, or a boolean expression (which already implies `authenticated`)",
            );
        }
        // Le mot seul, suivi de `;` ou de la dérogation `unscoped (...)`.
        let alone = matches!(self.peek_at(1), Tok::Semi)
            || self.is_kw_at(1, "unscoped")
            || self.is_kw_at(1, "unguarded")
            || self.is_kw_at(1, "limit")
            || self.is_kw_at(1, "else");
        let mut rule = if self.is_kw("public") && alone {
            self.bump();
            PolicyRule::Public
        } else if self.is_kw("authenticated") && alone {
            self.bump();
            PolicyRule::Authenticated
        } else if self.is_kw("operator") && alone {
            self.bump();
            PolicyRule::Operator
        } else {
            PolicyRule::Expr(self.expr()?)
        };
        // `else not_found` (issue #11) : juste après la condition.
        let mut else_not_found = false;
        let mut not_found_unless = None;
        if self.is_kw("else") {
            let at = self.span();
            if !matches!(rule, PolicyRule::Expr(_)) {
                return self.fail(
                    "E0101",
                    at,
                    "unexpected `else`: only a condition refuses a signed-in caller".into(),
                    "remove `else not_found`, or write the rule as a condition: `policy name: exists (select 1 from notes n where n.id = :id and n.owner = session.user_id) else not_found;` (`public` refuses nobody, `authenticated` sends a visitor without an account to the login page, `operator` already answers 404)".into(),
                );
            }
            self.bump();
            if !self.is_kw("not_found") {
                let at = self.span();
                return self.fail(
                    "E0101",
                    at,
                    "expected `not_found` after `else` in a policy".into(),
                    "write `else not_found` after the condition: a refusal then answers 404, as if the row did not exist; without it, a refusal answers 403".into(),
                );
            }
            self.bump();
            else_not_found = true;
            // Issue #40 : `else not_found and <suite>`. La garde répond 404,
            // la suite 403.
            if self.is_kw("and") {
                self.bump();
                let rest = self.expr()?;
                if let PolicyRule::Expr(guard) = rule {
                    let span = guard.span;
                    not_found_unless = Some(guard.clone());
                    rule = PolicyRule::Expr(Expr {
                        kind: ExprKind::And(Box::new(guard), Box::new(rest)),
                        span,
                    });
                }
            }
        }
        // `limit n [failures] per interval '...' [by account]` (banc n° 4) :
        // après la règle, avant les dérogations.
        let rule_to = self.pos;
        let limit = if self.is_kw("limit") {
            Some(self.policy_limit()?)
        } else {
            None
        };
        let tail_from = self.pos;
        // `unscoped (t1, t2)` : après la règle, jamais dans l'expression (une
        // expression complète n'est jamais suivie d'un mot).
        let mut unscoped = Vec::new();
        if self.is_kw("unscoped") {
            const FIX: &str = "name the tables whose writes are exempt from the write check: `policy name: <rule> unscoped (table_a, table_b);`";
            self.bump();
            self.expect(Tok::LParen, FIX)?;
            loop {
                unscoped.push(self.ident("a table name")?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, FIX)?;
        }
        // `unguarded (t1, t2)` (rapport n° 62) : la vue lit ces tables à
        // dessein sans le prédicat des autres vues.
        let mut unguarded = Vec::new();
        if self.is_kw("unguarded") {
            const FIX: &str = "name the tables the view reads on purpose without the predicate other views apply to them: `policy name: <rule> unguarded (table_a, table_b);`";
            self.bump();
            self.expect(Tok::LParen, FIX)?;
            loop {
                unguarded.push(self.ident("a table name")?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, FIX)?;
        }
        // Rapport n° 70, A-m4 : la limite écrite après les dérogations. Elle
        // est lue, pour que la correction porte la ligne entière.
        if self.is_kw("limit") {
            let (at, limit_from, tail_to) = (self.span(), self.pos, self.pos);
            if limit.is_some() {
                return self.fail(
                    "E0101",
                    at,
                    "unexpected `limit`: this policy already declares one".into(),
                    "keep one `limit`, after the rule: `policy name: <rule> limit 10 per interval '10 minutes' unscoped (t);`".into(),
                );
            }
            self.policy_limit()?;
            let line = format!(
                "policy {}: {} {} {};",
                target.name,
                self.text_of(rule_from, rule_to),
                self.text_of(limit_from, self.pos),
                self.text_of(tail_from, tail_to)
            );
            return self.fail(
                "E0101",
                at,
                "unexpected `limit` after `unscoped (...)` or `unguarded (...)`: the limit follows the rule".into(),
                format!("write the limit after the rule, before the exemptions: `{line}`"),
            );
        }
        // Rapport n° 84, m4 : `else not_found` après `limit`, `unscoped` ou
        // `unguarded` : dire où le placer.
        if self.is_kw("else") && matches!(self.peek_at(1), Tok::Word { text, .. } if text == "not_found") {
            let at = self.span();
            return self.fail(
                "E0101",
                at,
                "unexpected `else not_found` at the end of the policy".into(),
                "`else not_found` comes right after the condition, before `limit`, `unscoped` and `unguarded`: `policy a: <condition> else not_found limit 5 per interval '1 minute' unscoped (t);`".into(),
            );
        }
        self.end_decl("policy")?;
        Ok(PolicyDecl {
            target,
            rule,
            unscoped,
            unguarded,
            limit,
            else_not_found,
            not_found_unless,
        })
    }

    /// `limit <n> [failures] per interval '<n> <unit>' [by account]`.
    fn policy_limit(&mut self) -> PResult<PolicyLimit> {
        const FIX: &str = "write `limit <n> per interval '<n> <unit>'` after the rule, for example `policy name: public limit 10 per interval '10 minutes';` (counted per client address; add `failures` after the number to count refused calls only, `by account` at the end to count per signed-in account)";
        let span = self.bump().span;
        let (count, _) = self.uint("a number of calls")?;
        let failures = self.eat_kw("failures");
        self.expect_kw("per", FIX)?;
        let at = self.span();
        if !self.is_kw("interval") || !matches!(self.peek_at(1), Tok::Str(_)) {
            return self.unexpected("`interval '<n> <unit>'`", FIX);
        }
        self.bump();
        let Tok::Str(text) = self.bump().tok else {
            return Err(Abort);
        };
        let Some(micros) = interval_micros(&text) else {
            return self.fail(
                "E0110",
                at,
                format!("interval '{text}' is not part of Lingot"),
                "write one unsigned whole number and one unit among `second`, `minute`, `hour`, `day` (or their plurals), for example `interval '10 minutes'`".into(),
            );
        };
        let mut by_account = false;
        if self.eat_kw("by") {
            if self.eat_kw("account") {
                by_account = true;
            } else if self.is_kw("address") {
                return self.unexpected(
                    "`account`, `unscoped`, `unguarded` or `;`",
                    "remove `by address`: a limit counts per client address unless it says `by account`",
                );
            } else {
                return self.unexpected("`account`", FIX);
            }
        }
        Ok(PolicyLimit {
            count,
            failures,
            micros,
            text,
            by_account,
            span,
        })
    }

    /// `(param => valeur, ...)` : les arguments nommés d'une vue.
    /// `when (<condition>)` après une vue d'un `load` : les parenthèses
    /// sont exigées, le `or` qui suit appartient au `load`.
    fn load_when(&mut self) -> PResult<Option<Expr>> {
        if !self.eat_kw("when") {
            return Ok(None);
        }
        let fix =
            "write `load name = view_a(...) when (:p is not null) or view_b(...)`: the condition is in parentheses";
        self.expect(Tok::LParen, fix)?;
        let e = self.expr()?;
        self.expect(Tok::RParen, fix)?;
        Ok(Some(e))
    }

    fn named_args(&mut self, fix: &str) -> PResult<Vec<(Ident, Expr)>> {
        self.expect(Tok::LParen, fix)?;
        let mut args = Vec::new();
        if !self.eat(&Tok::RParen) {
            loop {
                if !matches!(self.peek_at(1), Tok::Arrow) {
                    return self.unexpected(
                        "a named argument",
                        "arguments are always named: `view(param => :value)`",
                    );
                }
                let arg = self.param_name("an argument name")?;
                self.bump();
                args.push((arg, self.primary()?));
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, "close the argument list with `)`")?;
        }
        Ok(args)
    }

    /// `(param => expression, ...)` : les arguments nommés d'un `perform`,
    /// chacun une expression complète.
    fn named_exprs(&mut self, fix: &str) -> PResult<Vec<(Ident, Expr)>> {
        self.expect(Tok::LParen, fix)?;
        let mut args = Vec::new();
        if !self.eat(&Tok::RParen) {
            loop {
                if !matches!(self.peek_at(1), Tok::Arrow) {
                    return self.unexpected("a named argument", fix);
                }
                let arg = self.param_name("an argument name")?;
                self.bump();
                args.push((arg, self.expr()?));
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, "close the argument list with `)`")?;
        }
        Ok(args)
    }

    /// `(clé => valeur, ...)` après `query` ou `json` : la clé est un nom nu
    /// ou une chaîne entre guillemets doubles.
    fn effect_pairs(&mut self, fix: &str) -> PResult<Vec<EffectPair>> {
        self.expect(Tok::LParen, fix)?;
        let mut out = Vec::new();
        loop {
            let span = self.span();
            let key = match self.peek().clone() {
                Tok::DStr(s) => {
                    self.bump();
                    s
                }
                Tok::Word { .. } => self.param_name("a key")?.name,
                _ => return self.unexpected("a key", fix),
            };
            self.expect(Tok::Arrow, fix)?;
            let value = self.primary()?;
            out.push(EffectPair { key, span, value });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "separate the pairs with `,` and close the list with `)`")?;
        Ok(out)
    }

    /// `then <action>(...)` ou `else <action>(...)` d'un effet.
    fn effect_call(&mut self, kw: &str) -> PResult<Option<EffectCall>> {
        if !self.eat_kw(kw) {
            return Ok(None);
        }
        let action = self.ident("an action name")?;
        let args = self.named_args(
            "write `then action_name(param => :param, status => response.status, body => response.body)`",
        )?;
        Ok(Some(EffectCall { action, args }))
    }

    /// `effect <nom>(<params>) as <méthode> "<url>" ...;` : les clauses
    /// viennent dans un seul ordre.
    fn effect_decl(&mut self) -> PResult<EffectDecl> {
        self.bump();
        let fix = "write `effect name(params) as post \"https://host/path\" [query (k => :p)] [header \"Name\" = <text>] [json (k => :p)] [retry 5 [every interval '30 seconds']] [then action(p => :p)] [else action(p => :p)];`, clauses in this order";
        let name = self.ident("an effect name")?;
        let params = self.params()?;
        self.expect_kw("as", fix)?;
        let Some(method) = Method::ALL.into_iter().find(|m| self.is_kw(m.word())) else {
            return self.unexpected("`get`, `post`, `put` or `delete`", fix);
        };
        self.bump();
        let url = match self.peek() {
            Tok::DStr(_) => self.dstring("an URL")?,
            _ => {
                return self.unexpected(
                    "an URL in double quotes",
                    "the URL of an effect is a literal: write `post \"https://api.example.com/v1/items/{id}\"`; a value only fills a `{param}` of the path or a `query (key => :param)`",
                );
            }
        };
        let query = if self.eat_kw("query") {
            self.effect_pairs("write `query (key => :param, \"other-key\" => 'literal')`")?
        } else {
            Vec::new()
        };
        let mut headers = Vec::new();
        while self.is_kw("header") {
            self.bump();
            let (name, span) = self.dstring("a header name")?;
            self.expect(
                Tok::Eq,
                "write `header \"Authorization\" = 'Bearer ' || secret('API_KEY')`",
            )?;
            let value = self.expr()?;
            headers.push(EffectHeader { name, span, value });
        }
        let json = if self.is_kw("json") {
            let span = self.bump().span;
            Some((
                self.effect_pairs("write `json (key => :param, \"otherKey\" => 'literal')`: one flat object")?,
                span,
            ))
        } else {
            None
        };
        let retry = if self.eat_kw("retry") {
            Some(self.uint("a number of attempts")?)
        } else {
            None
        };
        // Issue #12 : `every interval '<n> <unité>'`, lu sans réserver le mot.
        let retry_every = if retry.is_some() && self.eat_kw("every") {
            let span = self.span();
            if !self.is_kw("interval") || !matches!(self.peek_at(1), Tok::Str(_)) {
                return self.unexpected("`interval '<n> <unit>'`", "write `retry 20 every interval '30 seconds'`: a constant wait between two attempts, from 1 second to 2 hours");
            }
            self.bump();
            let Tok::Str(text) = self.bump().tok else {
                return Err(Abort);
            };
            match interval_micros(&text) {
                Some(m) if (1_000_000..=7_200_000_000).contains(&m) => Some((m, span)),
                _ => {
                    return self.fail(
                        "E0110",
                        span,
                        format!("retry interval '{text}' is not between 1 second and 2 hours"),
                        "write one whole number and one unit, from `interval '1 second'` to `interval '2 hours'`, for example `retry 20 every interval '30 seconds'`".into(),
                    );
                }
            }
        } else {
            None
        };
        let then = self.effect_call("then")?;
        let els = self.effect_call("else")?;
        if matches!(self.peek(), Tok::Word { text, .. } if ["query", "header", "json", "retry", "then"].contains(&text.as_str()))
        {
            return self.unexpected("`;`", fix);
        }
        self.end_decl("effect")?;
        Ok(EffectDecl {
            name,
            params,
            method,
            url,
            query,
            headers,
            json,
            retry,
            retry_every,
            then,
            els,
        })
    }

    /// `download "<chemin>" (<params>) from <vue>(<arguments nommés>) [as image | as csv | through <fonction>];`
    fn download_decl(&mut self) -> PResult<DownloadDecl> {
        self.bump();
        let fix = "write `download \"/files/{id}\" (id id) from file_view(id => :id);`";
        let (path, span) = self.dstring("a download path")?;
        let params = self.params()?;
        self.expect_kw("from", fix)?;
        let view = self.ident("a view name")?;
        let args = self.named_args(fix)?;
        // `from a(...) or b(...)` : la première vue dont la règle admet
        // l'appelant répond.
        let mut alts = Vec::new();
        while self.eat_kw("or") {
            let v = self.ident("a view name")?;
            alts.push((v, self.named_args(fix)?));
        }
        // `as image` ou `as csv` : les deux options, lues sans réserver les
        // mots `image` et `csv`.
        let (mut image, mut csv, mut csv_local, mut csv_plain, mut json) = (false, false, false, false, false);
        let mut max_rows = None;
        let mut through = None;
        let mut through_type = None;
        // `through f [type "..."]` : lu sans réserver les mots.
        if self.eat_kw("through") {
            through = Some(self.ident("an extension function name")?);
            if self.eat_kw("type") {
                through_type = Some(self.dstring("a media type such as \"text/csv\"")?);
            }
        } else if self.eat_kw("as") {
            if self.eat_kw("csv") {
                csv = true;
                // `local`, `plain` : lus sans réserver les mots.
                csv_local = self.eat_kw("local");
                csv_plain = !csv_local && self.eat_kw("plain");
            } else if self.eat_kw("json") {
                json = true;
            } else {
                self.expect_kw(
                    "image",
                    "a download ends with `as image` (an image shown in the page: `download \"/avatars/{id}\" (id id) from avatar_file(id => :id) as image;`), `as csv` (the rows of a list view, for programs: `download \"/exports/posts.csv\" () from my_posts() as csv;`) or `as csv local` (the same rows in the form of the language, for a spreadsheet: `;` and a decimal comma in French)",
                )?;
                image = true;
            }
        }
        // Rapport n° 80, m1 : un mot de trop après `as csv` ou `as image`
        // (`as csv lcoal`, `as image local`) nomme les formes admises.
        // Rapport n° 81, m4 : `type "..."` ne suit que `through f`.
        if self.is_kw("type") {
            return self.unexpected(
                "`;`",
                "`type \"...\"` only follows `through f`: it declares the type of a file made by a module (`download \"/e.csv\" () from v() through f type \"text/csv\";`); `as csv` and `as image` have their own type, and a stored file keeps the type read from its content",
            );
        }
        // `max n` (issue #38) : la coupe déclarée d'un export.
        if (csv || json) && self.is_kw("max") {
            self.eat_kw("max");
            let at = self.span();
            match self.peek().clone() {
                Tok::Int(n) if n.parse::<u64>().is_ok_and(|n| n >= 1) => {
                    self.bump();
                    max_rows = n.parse::<u64>().ok().map(|n| (n, at));
                }
                _ => {
                    return self.unexpected(
                        "a number of rows",
                        "write `max 10000` after `as csv` or `as json`: the file holds the first 10000 rows in the order of the view, complete",
                    );
                }
            }
        }
        if (csv || image || json) && matches!(self.peek(), Tok::Word { .. }) && !self.is_kw("limit") {
            let fix = if csv {
                "write `as csv;` (comma and decimal point, for programs), `as csv local;` (the form of the language, for a spreadsheet) or `as csv plain;` (without the byte order mark), then `max n` to keep the first n rows"
            } else if json {
                "write `as json;` or `as json max 10000;`: nothing else follows `as json`"
            } else {
                "write `as image;`: nothing follows it; `local` only follows `as csv`"
            };
            return self.unexpected("`;`", fix);
        }
        if self.is_kw("limit") {
            let v = view.name.clone();
            return self.limit_out_of_place("download", Some(&v));
        }
        self.end_decl("download")?;
        Ok(DownloadDecl {
            path,
            span,
            params,
            view,
            args,
            alts,
            image,
            csv,
            csv_local,
            csv_plain,
            json,
            max_rows,
            through,
            through_type,
        })
    }

    /// `layout "<gabarit>" load <nom> = <vue>(...) [load ...];`
    /// `extern function nom(params) returns <type> from "module.wasm";`
    fn extern_decl(&mut self) -> PResult<ExternDecl> {
        self.bump();
        let fix = "write `extern function name(params) returns <type> from \"module.wasm\";`, the module being a file of `ext/`";
        self.expect_kw("function", fix)?;
        let name = self.ident("an extension function name")?;
        let params = self.params()?;
        if self.is_kw("as") {
            return self.unexpected(
                "`returns`",
                "an `extern function` has no body in the source: its code is in the module; write `returns <type> from \"module.wasm\";`, or drop `extern` to write `function name(params) as <expression>;`",
            );
        }
        self.expect_kw("returns", fix)?;
        let returns = self.type_name("a result type")?;
        self.expect_kw("from", fix)?;
        let module = self.dstring("a module file name")?;
        self.end_decl("extern function")?;
        Ok(ExternDecl {
            name,
            params,
            returns,
            module,
        })
    }

    fn layout_decl(&mut self) -> PResult<LayoutDecl> {
        self.bump();
        let fix = "write `layout \"base.html\" load me = current_user();`";
        let file = self.dstring("a layout file name")?;
        let mut loads = Vec::new();
        while self.eat_kw("load") {
            let name = self.ident("a name for the loaded data")?;
            self.expect(Tok::Eq, fix)?;
            let view = self.ident("a view name")?;
            let args = self.named_args(fix)?;
            loads.push(Load {
                name,
                view,
                args,
                alts: Vec::new(),
                whens: Vec::new(),
            });
        }
        if loads.is_empty() {
            return self.unexpected("`load`", fix);
        }
        self.end_decl("layout")?;
        Ok(LayoutDecl { file, loads })
    }

    fn page_decl(&mut self) -> PResult<PageDecl> {
        self.bump();
        let (path, span) = self.dstring("a page path")?;
        let params = self.params()?;
        let authenticated = self.eat_kw("authenticated");
        let mut loads = Vec::new();
        while self.eat_kw("load") {
            let name = self.ident("a name for the loaded data")?;
            self.expect(Tok::Eq, "write `load name = view(param => value, ...)`")?;
            let view = self.ident("a view name")?;
            let args = self.named_args("write `load name = view(param => value, ...)`")?;
            // `or autre_vue(...)` : la première vue dont la règle admet
            // l'appelant répond. `when (...)` après une vue : la condition
            // sur les paramètres de la page qui la laisse répondre.
            let mut whens = vec![self.load_when()?];
            let mut alts = Vec::new();
            while self.eat_kw("or") {
                let fix = "write `load name = view_a(param => value, ...) or view_b(param => value, ...)`";
                let alt = self.ident("a view name")?;
                alts.push((alt, self.named_args(fix)?));
                whens.push(self.load_when()?);
            }
            if whens.iter().all(Option::is_none) {
                whens.clear();
            }
            loads.push(Load {
                name,
                view,
                args,
                alts,
                whens,
            });
        }
        if self.is_kw("authenticated") {
            return self.unexpected("`render`", "write `authenticated` before the first `load`");
        }
        // `cache interval '<n> <unité>'` (9 décembre 2026) : juste avant
        // `render`.
        let cache = if self.is_kw("cache") {
            let span = self.span();
            self.bump();
            let fix =
                "write `cache interval '<n> <unit>'` just before `render`, for example `cache interval '5 minutes'`";
            if !self.is_kw("interval") || !matches!(self.peek_at(1), Tok::Str(_)) {
                return self.unexpected("`interval '<n> <unit>'`", fix);
            }
            self.bump();
            let Tok::Str(text) = self.bump().tok else {
                return Err(Abort);
            };
            let Some(micros) = interval_micros(&text) else {
                return self.fail(
                    "E0110",
                    span,
                    format!("interval '{text}' is not part of Lingot"),
                    "write one unsigned whole number and one unit among `second`, `minute`, `hour`, `day` (or their plurals), for example `cache interval '5 minutes'`".into(),
                );
            };
            Some((micros / 1_000_000, span))
        } else {
            None
        };
        // `sitemap <vue>` (30 décembre 2026) : juste avant `render`.
        let sitemap = if self.eat_kw("sitemap") {
            Some(self.ident(
                "a view name: `sitemap guides_listed`, a public view without parameter that gives one row per address",
            )?)
        } else {
            None
        };
        if self.is_kw("limit") {
            let v = loads.first().map(|l| l.view.name.clone());
            return self.limit_out_of_place("page", v.as_deref());
        }
        self.expect_kw(
            "render",
            "write `page \"/path\" (params) [authenticated] [load ...] [cache interval '<n> <unit>'] [sitemap view] render \"file.html\" [layout \"base.html\"];`",
        )?;
        let render = self.dstring("a template file name")?;
        let layout = if self.eat_kw("layout") {
            Some(self.dstring("a layout file name")?)
        } else {
            None
        };
        if self.is_kw("limit") {
            let v = loads.first().map(|l| l.view.name.clone());
            return self.limit_out_of_place("page", v.as_deref());
        }
        self.end_decl("page")?;
        Ok(PageDecl {
            path,
            span,
            params,
            authenticated,
            loads,
            cache,
            sitemap,
            render,
            layout,
        })
    }

    fn expose_decl(&mut self) -> PResult<ExposeDecl> {
        self.bump();
        let fix =
            "write `expose view name as get \"/api/...\";` or `expose action name as post \"/api/...\" [status 201];`";
        let is_view = if self.eat_kw("view") {
            true
        } else if self.eat_kw("action") {
            false
        } else {
            return self.unexpected("`view` or `action`", fix);
        };
        let name = self.ident("a view or action name")?;
        // `expose view a or b as get ...` : plusieurs vues, une route.
        // `when (...)` après une vue (#43, 30 décembre 2026) : comme dans
        // un `load`, la vue n'est essayée que si la condition tient.
        let mut whens = vec![self.load_when()?];
        let mut alts = Vec::new();
        while self.eat_kw("or") {
            alts.push(self.ident("a view name")?);
            whens.push(self.load_when()?);
        }
        if whens.iter().all(Option::is_none) {
            whens.clear();
        }
        self.expect_kw("as", fix)?;
        let Some(method) = Method::ALL.into_iter().find(|m| self.is_kw(m.word())) else {
            return self.unexpected(
                "`get`, `post`, `put`, `patch` or `delete`",
                "views are exposed with `get`, actions with `post`, `put`, `patch` or `delete`",
            );
        };
        self.bump();
        let (path, path_span) = self.dstring("an API path")?;
        let status = if self.eat_kw("status") {
            let (n, sp) = self.uint("an HTTP status")?;
            if !(200..=299).contains(&n) {
                return self.fail(
                    "E0101",
                    sp,
                    format!("status {n} is not a success status"),
                    "use a status between 200 and 299, for example `status 201`".into(),
                );
            }
            Some(n as u16)
        } else {
            None
        };
        let returns = if self.eat_kw("returns") {
            Some(self.expose_returns()?)
        } else {
            None
        };
        let rows_only = if self.is_kw("rows") {
            let span = self.span();
            self.bump();
            self.expect_kw(
                "only",
                "write `rows only` after the path: the answer is `{\"rows\": [...]}` without `next_cursor`",
            )?;
            Some(span)
        } else {
            None
        };
        self.end_decl("expose")?;
        Ok(ExposeDecl {
            is_view,
            name,
            alts,
            whens,
            method_post: method == Method::Post,
            method,
            path,
            path_span,
            status,
            returns,
            rows_only,
        })
    }

    /// `<vue>(<param> => <nom>, ...)` après `returns` : chaque valeur est un
    /// nom nu, celui d'une valeur rendue par l'action ou d'un de ses
    /// paramètres.
    fn expose_returns(&mut self) -> PResult<ExposeReturns> {
        let fix = "write `returns view_name(param => name, ...)` after the path and `status`: each `name` is a value of the action's `return` or one of its parameters, without `:`";
        let view = self.ident("a view name")?;
        self.expect(Tok::LParen, fix)?;
        let mut args = Vec::new();
        if !self.eat(&Tok::RParen) {
            loop {
                let param = self.param_name("a parameter name of the view")?;
                self.expect(Tok::Arrow, fix)?;
                // Ni `:param`, ni littéral, ni `session.user_id`.
                if !matches!(self.peek(), Tok::Word { .. })
                    || ["session", "null", "true", "false"].iter().any(|k| self.is_kw(k))
                {
                    return self.unexpected("the name of a returned value or of an action parameter", fix);
                }
                args.push((param, self.param_name("a name")?));
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, "close the argument list with `)`")?;
        }
        Ok(ExposeReturns { view, args })
    }

    /// `test "<nom>" [seed "<dossier>"] as begin <étape>; ... end;` (issue
    /// #15). Étapes : `as '<email>'`, `as anonymous`, `as operator`,
    /// `[let x =] do <action>(...)`, `[let x =] see <vue>(...)`,
    /// `get "<chemin>"`, chacune suivie de ses `expect`.
    fn test_decl(&mut self) -> PResult<TestDecl> {
        self.bump();
        let fix = "write `test \"<name>\" as begin <step>; ... end;`, each step one of `as '<email>'`, `do <action>(...)`, `see <view>(...)`, `get \"/path\"`, followed by its `expect`";
        let span = self.span();
        let Tok::DStr(name) = self.peek().clone() else {
            return self.unexpected("the name of the test in double quotes", fix);
        };
        self.bump();
        let seed = if self.eat_kw("seed") {
            let at = self.span();
            let Tok::DStr(dir) = self.peek().clone() else {
                return self.unexpected(
                    "a folder in double quotes",
                    "write `seed \"<folder>\"`: a folder of CSV files, one per table, relative to the folder of the application",
                );
            };
            self.bump();
            Some((dir, at))
        } else {
            None
        };
        self.expect_kw("as", fix)?;
        self.expect_kw("begin", fix)?;
        let mut steps = Vec::new();
        while !self.is_kw("end") {
            if matches!(self.peek(), Tok::Eof) {
                return self.unexpected("`end`", "close the test with `end;`");
            }
            steps.push(self.test_step()?);
            self.expect(Tok::Semi, "end each step of a test with `;`")?;
        }
        self.bump();
        self.end_decl("test")?;
        Ok(TestDecl {
            name,
            span,
            seed,
            steps,
        })
    }

    fn test_step(&mut self) -> PResult<TestStep> {
        let fix = "a step is `as '<email>'`, `as anonymous`, `as operator`, `at '<timestamp>'`, `[let x =] do <action>(name => value, ...)`, `[let x =] see <view>(name => value, ...)` or `get \"/path\"`, followed by `expect ...`";
        let span = self.span();
        let bind = if self.eat_kw("let") {
            let name = self.ident("a name")?;
            self.expect(Tok::Eq, "write `let <name> = do ...` or `let <name> = see ...`")?;
            Some(name)
        } else {
            None
        };
        let kind = if self.eat_kw("as") {
            match self.peek().clone() {
                Tok::Str(email) => {
                    self.bump();
                    TestStepKind::As(TestCaller::Email(email))
                }
                Tok::Word { text, .. } if text == "anonymous" => {
                    self.bump();
                    TestStepKind::As(TestCaller::Anonymous)
                }
                Tok::Word { text, .. } if text == "operator" => {
                    self.bump();
                    TestStepKind::As(TestCaller::Operator)
                }
                _ => return self.unexpected("an email in single quotes, `anonymous` or `operator`", fix),
            }
        } else if self.eat_kw("do") {
            let action = self.ident("an action name")?;
            let args = self.test_args()?;
            TestStepKind::Do { action, args }
        } else if self.eat_kw("see") {
            let view = self.ident("a view name")?;
            let args = self.test_args()?;
            TestStepKind::See { view, args }
        } else if self.eat_kw("at") {
            let Tok::Str(ts) = self.peek().clone() else {
                return self.unexpected(
                    "a timestamp in single quotes",
                    "write `at '2027-03-01T08:00:00Z'`: the clock of the application stays there until the next `at`",
                );
            };
            self.bump();
            TestStepKind::At(ts)
        } else if self.eat_kw("get") {
            let Tok::DStr(path) = self.peek().clone() else {
                return self.unexpected(
                    "a path in double quotes",
                    "write `get \"/path\"`; `{x.field}` in it is replaced by a value bound by `let`",
                );
            };
            self.bump();
            TestStepKind::Get { path }
        } else {
            return self.unexpected("a step", fix);
        };
        let mut expects = Vec::new();
        // `expect 200 contains 'a' lacks 'b'` : un `expect` porte une ou
        // plusieurs attentes, jusqu'au `;`.
        while self.eat_kw("expect") {
            expects.push(self.test_expect()?);
            while !matches!(self.peek(), Tok::Semi | Tok::Eof) && !self.is_kw("expect") {
                expects.push(self.test_expect()?);
            }
        }
        Ok(TestStep {
            span,
            bind,
            kind,
            expects,
        })
    }

    /// `(<nom> => <valeur>, ...)`.
    fn test_args(&mut self) -> PResult<Vec<(Ident, TestValue)>> {
        let fix = "write the arguments by name: `(title => 'Hello', n => 3, note => :note.id)`";
        self.expect(Tok::LParen, fix)?;
        let mut args = Vec::new();
        if self.eat(&Tok::RParen) {
            return Ok(args);
        }
        loop {
            let name = self.param_name("a parameter name")?;
            self.expect(Tok::Arrow, fix)?;
            args.push((name, self.test_value()?));
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RParen, "close the argument list with `)`")?;
        Ok(args)
    }

    /// Littéral (`'a'`, `3`, `-2`, `12.50`, `true`, `false`, `null`) ou
    /// `:x.champ`, valeur liée par un `let` plus haut.
    fn test_value(&mut self) -> PResult<TestValue> {
        let fix = "write a literal (`'text'`, `3`, `12.50`, `true`, `null`) or `:x.field`, a field of the value bound by `let x = ...`";
        let span = self.span();
        let negative = self.eat(&Tok::Minus);
        let v = match self.peek().clone() {
            Tok::Int(t) => {
                let shown = if negative { format!("-{t}") } else { t.clone() };
                match shown.parse::<i64>() {
                    Ok(n) => TestValue::Int(n),
                    Err(_) => {
                        return self.fail(
                            "E0101",
                            span,
                            format!("number {shown} does not fit in an `int`"),
                            "an `int` is stored on 64 bits".into(),
                        );
                    }
                }
            }
            Tok::Dec(t) => match self.decimal(&t, negative, span)? {
                ExprKind::Dec(n, s) => TestValue::Dec(n, s),
                _ => return Err(Abort),
            },
            _ if negative => return self.unexpected("a number after `-`", fix),
            Tok::Str(t) => TestValue::Str(t),
            Tok::Word { text, .. } if text == "true" => TestValue::Bool(true),
            Tok::Word { text, .. } if text == "false" => TestValue::Bool(false),
            Tok::Word { text, .. } if text == "null" => TestValue::Null,
            Tok::Param(name) => {
                self.bump();
                let mut path = Vec::new();
                while self.eat(&Tok::Dot) {
                    path.push(self.param_name("a field name")?.name);
                }
                if path.is_empty() {
                    return self.fail(
                        "E1001",
                        span,
                        format!("`:{name}` names no field"),
                        format!("write `:{name}.<field>`, a field of the value that `let {name} = ...` bound"),
                    );
                }
                return Ok(TestValue::Ref {
                    name: Ident { name, span },
                    path,
                });
            }
            _ => return self.unexpected("a value", fix),
        };
        self.bump();
        Ok(v)
    }

    fn test_expect(&mut self) -> PResult<TestExpect> {
        let fix = "write `expect ok`, `expect 404`, `expect 'code'`, `expect rows 3`, `expect (field = value, ...)`, `expect contains 'text'` or `expect lacks 'text'`";
        let span = self.span();
        match self.peek().clone() {
            Tok::Word { text, .. } if text == "ok" => {
                self.bump();
                Ok(TestExpect::Ok(span))
            }
            Tok::Int(t) => {
                self.bump();
                match t.parse::<u16>() {
                    Ok(n) if (100..=599).contains(&n) => Ok(TestExpect::Status(n, span)),
                    _ => self.fail(
                        "E1001",
                        span,
                        format!("{t} is not an HTTP status"),
                        "write a status from 100 to 599, for example `expect 404`".into(),
                    ),
                }
            }
            Tok::Str(code) => {
                self.bump();
                Ok(TestExpect::Code(code, span))
            }
            Tok::Word { text, .. } if text == "rows" => {
                self.bump();
                let at = self.span();
                match self.peek().clone() {
                    Tok::Int(t) => {
                        self.bump();
                        match t.parse::<u64>() {
                            Ok(n) => Ok(TestExpect::Rows(n, span)),
                            Err(_) => self.fail("E0101", at, format!("{t} is too large"), "write a row count".into()),
                        }
                    }
                    _ => self.unexpected("a number of rows", fix),
                }
            }
            Tok::Word { text, .. } if text == "contains" || text == "lacks" => {
                self.bump();
                let Tok::Str(t) = self.peek().clone() else {
                    return self.unexpected("a text in single quotes", fix);
                };
                self.bump();
                Ok(if text == "contains" {
                    TestExpect::Contains(t, span)
                } else {
                    TestExpect::Lacks(t, span)
                })
            }
            Tok::LParen => {
                self.bump();
                let mut fields = Vec::new();
                loop {
                    let at = self.span();
                    let mut path = vec![self.param_name("a field name")?.name];
                    while self.eat(&Tok::Dot) {
                        path.push(self.param_name("a field name")?.name);
                    }
                    self.expect(
                        Tok::Eq,
                        "compare each field with `=`: `(title = 'Hello', done = false)`",
                    )?;
                    fields.push((path, at, self.test_value()?));
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RParen, "close the list of fields with `)`")?;
                Ok(TestExpect::Fields(fields))
            }
            _ => self.unexpected("an expectation", fix),
        }
    }

    /// `schedule <action> every interval '<n> <unité>';`
    fn schedule_decl(&mut self) -> PResult<ScheduleDecl> {
        self.bump();
        let fix = "write `schedule <action> every interval '<n> <unit>';`, for example `schedule purge every interval '10 minutes';`";
        let action = self.ident("an action name")?;
        self.expect_kw("every", fix)?;
        let span = self.span();
        if !self.is_kw("interval") || !matches!(self.peek_at(1), Tok::Str(_)) {
            return self.unexpected("`interval '<n> <unit>'`", fix);
        }
        self.bump();
        let Tok::Str(text) = self.bump().tok else {
            return Err(Abort);
        };
        let Some(micros) = interval_micros(&text) else {
            return self.fail(
                "E0110",
                span,
                format!("interval '{text}' is not part of Lingot"),
                "write one unsigned whole number and one unit among `second`, `minute`, `hour`, `day` (or their plurals), for example `interval '10 minutes'`".into(),
            );
        };
        self.end_decl("schedule")?;
        Ok(ScheduleDecl {
            action,
            micros,
            text,
            span,
        })
    }

    /// `migrate drop table t;`, `migrate drop column t.c;`,
    /// `migrate rename table a to b;`, `migrate rename column t.a to b;`
    fn migrate_decl(&mut self) -> PResult<MigrateDecl> {
        let span = self.bump().span;
        let fix = "write one of `migrate drop table <t>;`, `migrate drop column <t>.<c>;`, `migrate rename table <a> to <b>;`, `migrate rename column <t>.<a> to <b>;`";
        let rename = if self.eat_kw("drop") {
            false
        } else if self.eat_kw("rename") {
            true
        } else {
            return self.unexpected("`drop` or `rename`", fix);
        };
        let column = if self.eat_kw("table") {
            false
        } else if self.eat_kw("column") {
            true
        } else {
            return self.unexpected("`table` or `column`", fix);
        };
        let history = self.is_kw("history") && matches!(self.peek_at(1), Tok::LParen);
        if history && (rename || column) {
            let span = self.span();
            return self.fail(
                "E0701",
                span,
                "the history of a table is renamed and changed with its table".into(),
                "rename or drop the table or its columns (`migrate rename table <a> to <b>;`, `migrate drop column <t>.<c>;`): its history follows; only `migrate drop table history(<t>);` names a history, to delete it once `with history` is removed".into(),
            );
        }
        let table = self.table_name()?;
        let col = if column {
            self.expect(Tok::Dot, fix)?;
            Some(self.ident("a column name")?)
        } else {
            None
        };
        let to = if rename {
            self.expect_kw("to", fix)?;
            Some(self.ident("the new name")?)
        } else {
            None
        };
        self.expect(Tok::Semi, fix)?;
        let op = match (col, to) {
            (None, None) => MigrateOp::DropTable(table),
            (Some(c), None) => MigrateOp::DropColumn(table, c),
            (None, Some(b)) => MigrateOp::RenameTable(table, b),
            (Some(a), Some(b)) => MigrateOp::RenameColumn(table, a, b),
        };
        Ok(MigrateDecl { op, span })
    }

    // ---- select ----

    /// `scan (...)` ne suit que le corps d'une vue : partout ailleurs, une
    /// lecture reste bornée par une égalité.
    fn no_scan(&mut self, what: &str) -> PResult<()> {
        if self.is_kw("scan") && matches!(self.peek_at(1), Tok::LParen) {
            let span = self.span();
            return self.fail(
                "E0406",
                span,
                format!("`scan (...)` is not allowed in {what}"),
                "remove `scan (...)`: only a view declares a scan, last in the view (`view v() as select ... limit 200 scan (<table>);`); an action, a `let`, a policy, a predicate and a subquery reach each table by an equality on a parameter, on `session.user_id` or on a joined column".into(),
            );
        }
        Ok(())
    }

    fn select(&mut self) -> PResult<Select> {
        let view_body = std::mem::take(&mut self.view_body);
        let array_body = std::mem::take(&mut self.array_body);
        let span = self.bump().span;
        if self.is_kw("distinct") {
            return self.unsupported(
                "`distinct`",
                "use `group by` on the selected columns, or `exists (...)` instead of a join that duplicates rows",
            );
        }
        let items = self.select_items(true)?;
        self.select_rest(view_body, array_body, span, items)
    }

    /// Les colonnes d'un `select` (`from` les suit) ou d'un `columns`.
    fn select_items(&mut self, before_from: bool) -> PResult<Vec<SelectItem>> {
        let mut items = Vec::new();
        loop {
            if matches!(self.peek(), Tok::Star)
                || (matches!(self.peek_at(1), Tok::Dot) && matches!(self.peek_at(2), Tok::Star))
            {
                return self.unsupported("`select *`", "list the columns the screen needs: `select x.id, x.name`");
            }
            let expr = self.expr()?;
            let mut object = None;
            let alias = if self.eat_kw("as") {
                let first = self.ident("an alias")?;
                // Alias pointé `as objet.clé` : un seul niveau.
                if self.eat(&Tok::Dot) {
                    let key = self.ident("a key of the nested object")?;
                    if matches!(self.peek(), Tok::Dot) {
                        return self.fail(
                            "E0220",
                            first.span,
                            format!(
                                "a dotted alias has one level: `{}.{}` cannot be nested further",
                                first.name, key.name
                            ),
                            format!(
                                "write `as {}.{}_<key>`, or select the deeper values in a second object: `as {}.<key>`",
                                first.name, key.name, key.name
                            ),
                        );
                    }
                    object = Some(first);
                    Some(key)
                } else {
                    Some(first)
                }
            } else if matches!(self.peek(), Tok::Word { text, .. } if text != "from" || !before_from) {
                return self.unexpected(
                    if before_from { "`,` or `from`" } else { "`,` or `;`" },
                    if before_from {
                        "write the alias with `as`: `expr as name`"
                    } else {
                        "write the alias with `as`: `expr as name`; `columns` holds columns only, the `from`, `where` and `order by` stay in each view"
                    },
                );
            } else {
                None
            };
            items.push(SelectItem { expr, alias, object });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        Ok(items)
    }

    /// La suite d'un `select`, à partir de `from`.
    fn select_rest(
        &mut self,
        view_body: bool,
        array_body: bool,
        span: Span,
        items: Vec<SelectItem>,
    ) -> PResult<Select> {
        self.expect_kw("from", "a select reads from a table: `select ... from table alias`")?;
        let mut series = None;
        let each = self.is_kw("json_each");
        let from = if (self.is_kw("generate_series") || each) && matches!(self.peek_at(1), Tok::LParen) {
            let (form, no_as) = if each {
                (
                    "write `from json_each(<document>, '/path') e`, then read `e.value` (a `json`) and `e.index` (an `int`)",
                    "write the alias without `as`: `json_each(:doc, '/items') e`",
                )
            } else {
                (
                    "write `from generate_series(<first>, <last>) g` or `from generate_series(<first>, <last>, <step>) g`, then read `g.value`",
                    "write the alias without `as`: `generate_series(0, 35) g`",
                )
            };
            let table = self.ident("a table name")?;
            self.bump();
            let mut args = Vec::new();
            if !matches!(self.peek(), Tok::RParen) {
                loop {
                    args.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
            }
            self.expect(Tok::RParen, form)?;
            if self.is_kw("as") {
                return self.unexpected("an alias", no_as);
            }
            let alias = match self.peek() {
                Tok::Word { text, .. } if !RESERVED.contains(&text.as_str()) && text != "join" && text != "left" => {
                    self.ident("an alias")?
                }
                _ => return self.unexpected("an alias", form),
            };
            series = Some(args);
            TableRef { table, alias }
        } else {
            self.table_ref()?
        };
        if matches!(self.peek(), Tok::Comma) {
            return self.unsupported(
                "a comma-separated `from` list",
                "join tables explicitly: `from a x join b y on y.a_id = x.id`",
            );
        }
        let mut joins = Vec::new();
        loop {
            let left = if self.is_kw("join") {
                self.bump();
                false
            } else if self.is_kw("left") {
                self.bump();
                if self.is_kw("outer") {
                    return self.unexpected("`join`", "write `left join` (without `outer`)");
                }
                self.expect_kw("join", "write `left join`")?;
                true
            } else if self.is_kw("inner") {
                return self.unexpected("a clause", "write `join` (without `inner`)");
            } else if self.is_kw("right") || self.is_kw("full") || self.is_kw("cross") || self.is_kw("natural") {
                return self.unsupported(
                    "this kind of join",
                    "use `join` or `left join` with `on a.col = b.col`; reorder the tables instead of a right join",
                );
            } else {
                break;
            };
            let table = self.table_ref()?;
            if self.is_kw("using") {
                return self.unsupported("`join ... using`", "write `on a.col = b.col`");
            }
            self.expect_kw("on", "a join needs its condition: `join t x on x.col = y.col`")?;
            let on = self.expr()?;
            joins.push(Join { left, table, on });
        }
        let where_ = if self.eat_kw("where") { Some(self.expr()?) } else { None };
        let mut group_by = Vec::new();
        if self.eat_kw("group") {
            self.expect_kw("by", "write `group by`")?;
            loop {
                group_by.push(self.expr()?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        if self.is_kw("having") {
            return self.unsupported(
                "`having`",
                "filter rows with `where` before grouping, or use `count(...) filter (where ...)`",
            );
        }
        let mut order_by = Vec::new();
        if self.eat_kw("order") {
            self.expect_kw("by", "write `order by`")?;
            loop {
                let expr = self.expr()?;
                let desc = if self.eat_kw("desc") {
                    true
                } else {
                    self.eat_kw("asc");
                    false
                };
                let nulls_first = if self.eat_kw("nulls") {
                    if self.eat_kw("first") {
                        Some(true)
                    } else if self.eat_kw("last") {
                        Some(false)
                    } else {
                        return self.unexpected("`first` or `last`", "write `nulls first` or `nulls last`");
                    }
                } else {
                    None
                };
                order_by.push(OrderItem {
                    expr,
                    desc,
                    nulls_first,
                });
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        // `limit <expr> max n [offset <expr>]` (26 décembre 2026, #39) : dans
        // un `array(...)` seulement, une taille calculée bornée par `max`, et
        // des lignes sautées.
        let mut limit_by = None;
        let mut offset = None;
        let limit = if self.eat_kw("limit") {
            if array_body && !matches!(self.peek(), Tok::Int(_)) {
                limit_by = Some(self.expr()?);
                if !self.eat_kw("max") {
                    return self.unexpected(
                        "`max`",
                        "a computed limit has a literal maximum: `limit coalesce(:size, 25) max 100`",
                    );
                }
                Some(self.uint("a maximum row limit")?)
            } else {
                let n = self.uint("a row limit")?;
                if array_body && self.eat_kw("max") {
                    limit_by = Some(Expr {
                        kind: ExprKind::Int(n.0 as i64),
                        span: n.1,
                    });
                    Some(self.uint("a maximum row limit")?)
                } else {
                    Some(n)
                }
            }
        } else {
            None
        };
        if array_body && limit.is_some() && self.eat_kw("offset") {
            offset = Some(self.expr()?);
        }
        if self.is_kw("offset") {
            return self.unsupported(
                "`offset`",
                if array_body {
                    "in an `array(...)`, `offset` follows the limit: `order by x.rank limit :size max 100 offset (:page - 1) * :size`"
                } else {
                    "use cursor pagination: end the view with `page n` and pass `cursor`; to jump to page N, `page 20 numbered 50`"
                },
            );
        }
        if self.is_kw("union") || self.is_kw("intersect") || self.is_kw("except") {
            return self.unsupported(
                "a set operation (`union`, `intersect`, `except`)",
                "write one view per query, or combine conditions with `or` and `exists (...)`",
            );
        }
        if self.is_kw("where") || self.is_kw("group") || self.is_kw("order") || self.is_kw("join") {
            return self.unexpected(
                "the end of the select",
                "clauses come in this order: `from`, `join`, `where`, `group by`, `order by`, `limit`",
            );
        }
        if !view_body {
            self.no_scan("a subquery, a `let` or an `insert ... select`")?;
        }
        Ok(Select {
            items,
            from,
            series,
            joins,
            where_,
            group_by,
            order_by,
            limit,
            limit_by,
            offset,
            span,
        })
    }

    /// Le nom d'une table lue : un identifiant, ou `history(<table>)`,
    /// l'historique d'une table `with history`, dont le nom porte alors les
    /// parenthèses (le vérificateur dit où il se lit).
    fn table_name(&mut self) -> PResult<Ident> {
        if self.is_kw("history") && matches!(self.peek_at(1), Tok::LParen) {
            let span = self.bump().span;
            self.bump();
            let inner = self.ident("the table whose history is read")?;
            self.expect(Tok::RParen, "write `history(<table>) h`: the history of one table")?;
            return Ok(Ident {
                name: format!("history({})", inner.name),
                span,
            });
        }
        self.ident("a table name")
    }

    fn table_ref(&mut self) -> PResult<TableRef> {
        if matches!(self.peek(), Tok::LParen) {
            return self.unsupported(
                "a subquery in `from`",
                "read from tables only; use `exists (...)` or `array(select ...)` for nested data",
            );
        }
        if self.is_kw("json_each") && matches!(self.peek_at(1), Tok::LParen) {
            let span = self.span();
            return self.fail(
                "E0408",
                span,
                "`json_each` is only the first source of a `from`".into(),
                "start from the document's list: `insert into t (...) select ... from json_each(:doc, '/items') e`"
                    .into(),
            );
        }
        if self.is_kw("generate_series") && matches!(self.peek_at(1), Tok::LParen) {
            let span = self.span();
            return self.fail(
                "E0407",
                span,
                "`generate_series` is only the first source of a `from`".into(),
                "start from the series and join the tables: `from generate_series(0, 6) g join slots s on s.day_no = g.value`".into(),
            );
        }
        let table = self.table_name()?;
        if self.is_kw("as") {
            return self.unexpected("an alias", &format!("write the alias without `as`: `{} x`", table.name));
        }
        let first = table.name.chars().next().unwrap_or('t');
        match self.peek() {
            Tok::Word { text, .. }
                if !RESERVED.contains(&text.as_str())
                    && !["inner", "right", "full", "cross", "natural", "using"].contains(&text.as_str()) =>
            {
                let alias = self.ident("an alias")?;
                Ok(TableRef { table, alias })
            }
            _ => self.unexpected(
                "a table alias",
                &format!("every table has an alias: `{} {first}`", table.name),
            ),
        }
    }

    // ---- Expressions ----

    fn enter(&mut self) -> PResult<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            let span = self.span();
            return self.fail(
                "E0106",
                span,
                format!("expression nested more than {MAX_DEPTH} levels deep"),
                "name the inner conditions with `predicate` declarations and call them".into(),
            );
        }
        Ok(())
    }

    fn term(&mut self) -> PResult<()> {
        self.terms += 1;
        if self.terms > MAX_TERMS {
            let span = self.span();
            return self.fail(
                "E0106",
                span,
                format!("more than {MAX_TERMS} `and`/`or`/`not` operators in one declaration"),
                "split the condition into `predicate` declarations, or use `in (...)` for a list of literals".into(),
            );
        }
        Ok(())
    }

    fn expr(&mut self) -> PResult<Expr> {
        self.enter()?;
        let r = self.or_expr();
        self.depth -= 1;
        r
    }

    fn or_expr(&mut self) -> PResult<Expr> {
        let mut left = self.and_expr()?;
        while self.is_kw("or") {
            self.term()?;
            let span = self.bump().span;
            let right = self.and_expr()?;
            left = Expr {
                kind: ExprKind::Or(Box::new(left), Box::new(right)),
                span,
            };
        }
        Ok(left)
    }

    fn and_expr(&mut self) -> PResult<Expr> {
        let mut left = self.not_expr()?;
        while self.is_kw("and") {
            self.term()?;
            let span = self.bump().span;
            let right = self.not_expr()?;
            left = Expr {
                kind: ExprKind::And(Box::new(left), Box::new(right)),
                span,
            };
        }
        Ok(left)
    }

    fn not_expr(&mut self) -> PResult<Expr> {
        if self.is_kw("not") {
            self.term()?;
            self.enter()?;
            let span = self.bump().span;
            let inner = self.not_expr();
            self.depth -= 1;
            let inner = inner?;
            let kind = match inner.kind {
                ExprKind::Exists { select, negated } => ExprKind::Exists {
                    select,
                    negated: !negated,
                },
                _ => ExprKind::Not(Box::new(inner)),
            };
            return Ok(Expr { kind, span });
        }
        self.cmp_expr()
    }

    /// Compte un opérateur arithmétique : même plafond que les opérateurs
    /// logiques, pour la même raison (la vérification et l'évaluation sont
    /// récursives).
    fn arith_term(&mut self) -> PResult<()> {
        self.terms += 1;
        if self.terms > MAX_TERMS {
            let span = self.span();
            return self.fail(
                "E0106",
                span,
                format!("more than {MAX_TERMS} operators in one declaration"),
                "store the intermediate value in a column, or pass it as a parameter".into(),
            );
        }
        Ok(())
    }

    /// `a + b`, `a - b` : associatif à gauche.
    fn arith(&mut self) -> PResult<Expr> {
        let mut left = self.product()?;
        loop {
            let op = match self.peek() {
                Tok::Minus => ArithOp::Sub,
                Tok::Other(o) if o == "+" => ArithOp::Add,
                _ => return Ok(left),
            };
            self.arith_term()?;
            let span = self.bump().span;
            let right = self.product()?;
            left = Expr {
                kind: ExprKind::Arith(op, Box::new(left), Box::new(right)),
                span,
            };
        }
    }

    /// `a * b`, `a / b`, `a % b` : lient plus fort que `+` et `-`, associatifs
    /// à gauche.
    fn product(&mut self) -> PResult<Expr> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => ArithOp::Mul,
                Tok::Other(o) if o == "/" => ArithOp::Div,
                Tok::Other(o) if o == "%" => ArithOp::Mod,
                _ => return Ok(left),
            };
            self.arith_term()?;
            let span = self.bump().span;
            let right = self.unary()?;
            left = Expr {
                kind: ExprKind::Arith(op, Box::new(left), Box::new(right)),
                span,
            };
        }
    }

    /// Moins unaire. Devant un littéral, `primary` lit un nombre négatif.
    fn unary(&mut self) -> PResult<Expr> {
        if matches!(self.peek(), Tok::Minus) && !matches!(self.peek_at(1), Tok::Int(_) | Tok::Dec(_)) {
            self.arith_term()?;
            self.enter()?;
            let span = self.bump().span;
            let inner = self.unary();
            self.depth -= 1;
            return Ok(Expr {
                kind: ExprKind::Neg(Box::new(inner?)),
                span,
            });
        }
        self.primary()
    }

    /// `a || b` : concaténation. Lie moins fort que `+` et `-`, plus fort que
    /// les comparaisons ; associatif à gauche (comme PostgreSQL).
    fn concat(&mut self) -> PResult<Expr> {
        let mut left = self.arith()?;
        while matches!(self.peek(), Tok::Other(o) if o == "||") {
            self.arith_term()?;
            let span = self.bump().span;
            let right = self.arith()?;
            left = Expr {
                kind: ExprKind::Concat(Box::new(left), Box::new(right)),
                span,
            };
        }
        Ok(left)
    }

    fn cmp_expr(&mut self) -> PResult<Expr> {
        let left = self.concat()?;
        let span = self.span();
        let op = match self.peek().clone() {
            Tok::Eq => Some(CmpOp::Eq),
            Tok::Ne => Some(CmpOp::Ne),
            Tok::Lt => Some(CmpOp::Lt),
            Tok::Le => Some(CmpOp::Le),
            Tok::Gt => Some(CmpOp::Gt),
            Tok::Ge => Some(CmpOp::Ge),
            Tok::Other(o) => {
                return match o.as_str() {
                    "!=" => self.unexpected("an operator", "write `<>` for « not equal »"),
                    "==" => self.unexpected("an operator", "write `=` for « equal »"),
                    "::" => self.unsupported(
                        "a type cast",
                        "types are checked at compile time; declare the parameter or column with the right type",
                    ),
                    _ => self.unsupported(
                        &format!("the operator `{o}`"),
                        "the operators are `+`, `-`, `*`, `/`, `%`, `||` and the comparisons `=`, `<>`, `<`, `<=`, `>`, `>=`; compute anything else in the caller or store it",
                    ),
                };
            }
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let right = self.concat()?;
            return Ok(Expr {
                kind: ExprKind::Cmp(op, Box::new(left), Box::new(right)),
                span,
            });
        }
        if self.is_kw("is") {
            self.bump();
            let negated = self.eat_kw("not");
            if self.is_kw("true") || self.is_kw("false") {
                return self.unexpected("`null`", "compare booleans with `=`: `col = true`");
            }
            if self.eat_kw("absent") {
                return Ok(Expr {
                    kind: ExprKind::IsAbsent {
                        expr: Box::new(left),
                        negated,
                    },
                    span,
                });
            }
            self.expect_kw(
                "null",
                "write `is null` or `is not null` (`is absent` for an action parameter declared `= absent`)",
            )?;
            return Ok(Expr {
                kind: ExprKind::IsNull {
                    expr: Box::new(left),
                    negated,
                },
                span,
            });
        }
        if self.is_kw("not") && (self.is_kw_at(1, "in") || self.is_kw_at(1, "between") || self.is_kw_at(1, "like")) {
            return self.unexpected(
                "an operator",
                "put `not` in front of the whole condition: `not (x in (...))`, `not (x between a and b)`",
            );
        }
        // `in batches` termine une instruction d'action : ce n'est pas une liste.
        if self.is_kw("in") && !self.is_kw_at(1, "batches") {
            self.bump();
            self.expect(Tok::LParen, "write `in ('a', 'b')` with literal values")?;
            if self.is_kw("select") {
                return self.unsupported(
                    "`in (select ...)`",
                    "write `exists (select 1 from t x where x.col = <value> and ...)`",
                );
            }
            let mut items = Vec::new();
            loop {
                items.push(self.primary()?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(Tok::RParen, "close the list with `)`")?;
            return Ok(Expr {
                kind: ExprKind::InList(Box::new(left), items),
                span,
            });
        }
        if self.is_kw("between") {
            self.bump();
            let lo = self.concat()?;
            self.expect_kw("and", "write `between <low> and <high>`")?;
            let hi = self.concat()?;
            return Ok(Expr {
                kind: ExprKind::Between(Box::new(left), Box::new(lo), Box::new(hi)),
                span,
            });
        }
        if self.is_kw("like") || self.is_kw("ilike") || self.is_kw("similar") {
            return self.unsupported(
                "pattern matching (`like`)",
                "search a substring with `contains(col, :p)` (exact bytes, no wildcard; ignore case with `contains(lower(col), lower(:p))`), or compare with `=`",
            );
        }
        Ok(left)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let span = self.span();
        if let Tok::Other(o) = self.peek()
            && matches!(o.as_str(), "$" | "?" | "@")
        {
            return self.unexpected(
                "a value",
                "parameters are named: declare `(name type)` in the header and write `:name`",
            );
        }
        let kind = match self.peek().clone() {
            Tok::Int(s) => {
                self.bump();
                match s.parse::<i64>() {
                    Ok(n) => ExprKind::Int(n),
                    Err(_) => {
                        return self.fail(
                            "E0101",
                            span,
                            format!("number {s} does not fit in an `int`"),
                            "use a value between -9223372036854775808 and 9223372036854775807".into(),
                        );
                    }
                }
            }
            Tok::Dec(s) => {
                self.bump();
                self.decimal(&s, false, span)?
            }
            Tok::Minus => {
                self.bump();
                match self.peek().clone() {
                    Tok::Dec(s) => {
                        self.bump();
                        self.decimal(&s, true, span)?
                    }
                    Tok::Int(s) => {
                        self.bump();
                        match format!("-{s}").parse::<i64>() {
                            Ok(n) => ExprKind::Int(n),
                            Err(_) => {
                                return self.fail(
                                    "E0101",
                                    span,
                                    format!("number -{s} does not fit in an `int`"),
                                    "use a value between -9223372036854775808 and 9223372036854775807".into(),
                                );
                            }
                        }
                    }
                    _ => {
                        return self.unexpected(
                            "a number",
                            "only a literal value is allowed here: write the number right after `-`",
                        );
                    }
                }
            }
            Tok::Str(s) => {
                self.bump();
                ExprKind::Str(s)
            }
            Tok::DStr(s) => {
                return self.fail(
                    "E0101",
                    span,
                    "text values are written in single quotes".into(),
                    format!("write '{}'", s.replace('\'', "''")),
                );
            }
            Tok::Param(p) => {
                self.bump();
                ExprKind::Param(p)
            }
            Tok::LParen => {
                self.bump();
                if self.is_kw("select") {
                    // Seule la sous-requête d'agrégat existe : sa projection
                    // appelle `count`, `sum`, `min` ou `max`, seul ou dans un
                    // calcul (`(100 * sum(x.a) + 270) / 540`).
                    let mut aggregate = false;
                    let (mut n, mut depth) = (1, 0usize);
                    loop {
                        match self.peek_at(n) {
                            Tok::Eof => break,
                            Tok::LParen => depth += 1,
                            Tok::RParen if depth == 0 => break,
                            Tok::RParen => depth -= 1,
                            Tok::Word { text, .. } if depth == 0 && text == "from" => break,
                            Tok::Word { text, .. }
                                if matches!(text.as_str(), "count" | "sum" | "min" | "max")
                                    && matches!(self.peek_at(n + 1), Tok::LParen) =>
                            {
                                aggregate = true;
                                break;
                            }
                            _ => {}
                        }
                        n += 1;
                    }
                    if !aggregate {
                        return self.unsupported(
                            "a scalar subquery",
                            "only an aggregate per row exists: `(select count(*) from t x where x.parent_id = p.id) as n`; use `exists (select ...)` for a test, `array(select ...)` for nested rows, or a `join`",
                        );
                    }
                    let select = Box::new(self.select()?);
                    self.expect(Tok::RParen, "close the subquery with `)`")?;
                    return Ok(Expr {
                        kind: ExprKind::Scalar(select),
                        span,
                    });
                }
                let inner = self.expr()?;
                self.expect(Tok::RParen, "close the parenthesis with `)`")?;
                return Ok(inner);
            }
            Tok::Word { text, .. } => match text.as_str() {
                "null" => {
                    self.bump();
                    ExprKind::Null
                }
                "true" => {
                    self.bump();
                    ExprKind::Bool(true)
                }
                "false" => {
                    self.bump();
                    ExprKind::Bool(false)
                }
                "exists" | "array" => {
                    self.bump();
                    self.expect(Tok::LParen, &format!("write `{text}(select ...)`"))?;
                    if !self.is_kw("select") {
                        return self.unexpected("`select`", &format!("write `{text}(select ...)`"));
                    }
                    self.array_body = text == "array";
                    let select = Box::new(self.select()?);
                    self.expect(Tok::RParen, "close the subquery with `)`")?;
                    if text == "exists" {
                        ExprKind::Exists { select, negated: false }
                    } else {
                        ExprKind::Array(select)
                    }
                }
                "session" => {
                    self.bump();
                    let fix = "the session values are `session.user_id` (the account, `null` without one) and `session.visitor` (the browser, with or without an account)";
                    self.expect(Tok::Dot, fix)?;
                    if self.eat_kw("visitor") {
                        ExprKind::SessionVisitor
                    } else if self.eat_kw("user_id") {
                        ExprKind::SessionUserId
                    } else {
                        return self.unexpected("`user_id` or `visitor`", fix);
                    }
                }
                "interval" if matches!(self.peek_at(1), Tok::Str(_)) => {
                    self.bump();
                    let Tok::Str(text) = self.bump().tok else {
                        return Err(Abort);
                    };
                    match interval_micros(&text) {
                        Some(micros) => ExprKind::Interval { micros, text },
                        None => {
                            return self.fail(
                                "E0110",
                                span,
                                format!("interval '{text}' is not part of Lingot"),
                                "write `interval '<n> <unit>'`: one unsigned whole number and one unit among `second`, `minute`, `hour`, `day` (or their plurals), for example `interval '90 minutes'`; for any other duration multiply: `:n * interval '1 minute'`".into(),
                            );
                        }
                    }
                }
                "extract" if matches!(self.peek_at(1), Tok::LParen) => {
                    let form = "write `extract(<field> from <value>)`, for example `extract(hour from t.starts_at)`";
                    self.bump();
                    self.bump();
                    // Banc n° 1 : `extract(:body)`, appel d'une fonction de
                    // l'application qui porte le nom de la fonction intégrée.
                    if !matches!(self.peek(), Tok::Word { .. }) || !self.is_kw_at(1, "from") {
                        let span = self.span();
                        let found = self.peek().show();
                        return self.fail(
                            "E0101",
                            span,
                            format!("unexpected {found}: `extract` is the built-in `extract(<field> from <value>)`"),
                            "to read a part of a date, write `extract(<field> from <value>)`, as in `extract(hour from t.starts_at)` (fields: year, month, day, hour, minute, second, dow, epoch); a function or `extern function` of your own cannot be named `extract`: rename it (`app_extract`) where it is declared and here".to_string(),
                        );
                    }
                    let field = self.ident("a field name")?;
                    self.expect_kw("from", form)?;
                    self.enter()?;
                    let inner = self.expr();
                    self.depth -= 1;
                    let inner = inner?;
                    self.expect(Tok::RParen, form)?;
                    ExprKind::Extract {
                        field,
                        expr: Box::new(inner),
                    }
                }
                "case" => {
                    self.bump();
                    if !self.is_kw("when") {
                        return self.unsupported(
                            "`case <value> when ...`",
                            "write the searched form, with a full condition in each branch: `case when x.status = 'open' then 1 when x.status = 'late' then 2 else 0 end`",
                        );
                    }
                    let form = "write `case when <condition> then <value> [when ...] [else <value>] end`";
                    let mut whens = Vec::new();
                    while self.eat_kw("when") {
                        self.term()?;
                        let cond = self.expr()?;
                        self.expect_kw("then", form)?;
                        let value = self.expr()?;
                        whens.push((cond, value));
                    }
                    let els = if self.eat_kw("else") {
                        Some(Box::new(self.expr()?))
                    } else {
                        None
                    };
                    self.expect_kw("end", form)?;
                    ExprKind::Case { whens, els }
                }
                "cast" => {
                    return self.unsupported(
                        "`cast`",
                        "types are checked at compile time; declare the parameter or column with the right type",
                    );
                }
                "select" => {
                    return self.unsupported(
                        "a subquery here",
                        "use `exists (select ...)`, `array(select ...)` or a `join`",
                    );
                }
                _ => {
                    let name = self.ident("a value")?;
                    if matches!(self.peek(), Tok::LParen) {
                        self.bump();
                        let mut args = Vec::new();
                        let mut star = false;
                        if matches!(self.peek(), Tok::Star) {
                            self.bump();
                            star = true;
                        } else if self.is_kw("distinct") {
                            return self.unsupported(
                                "`distinct` in an aggregate",
                                "count rows of a table where the value is unique, or `group by` first",
                            );
                        } else if !matches!(self.peek(), Tok::RParen) {
                            loop {
                                args.push(self.expr()?);
                                if !self.eat(&Tok::Comma) {
                                    break;
                                }
                            }
                        }
                        self.expect(Tok::RParen, "close the argument list with `)`")?;
                        let filter = if self.is_kw("filter") {
                            self.bump();
                            self.expect(Tok::LParen, "write `filter (where <condition>)`")?;
                            self.expect_kw("where", "write `filter (where <condition>)`")?;
                            let f = self.expr()?;
                            self.expect(Tok::RParen, "close the filter with `)`")?;
                            Some(Box::new(f))
                        } else {
                            None
                        };
                        if self.is_kw("over") {
                            return self.unsupported(
                                "a window function (`over`)",
                                "use `group by` with aggregates, or `array(select ... order by ... limit n)`",
                            );
                        }
                        ExprKind::Call {
                            name: name.name,
                            args,
                            star,
                            filter,
                        }
                    } else if matches!(self.peek(), Tok::Dot) {
                        self.bump();
                        let col = self.ident("a column name")?;
                        ExprKind::Column {
                            table: Some(name.name),
                            name: col.name,
                        }
                    } else {
                        ExprKind::Column {
                            table: None,
                            name: name.name,
                        }
                    }
                }
            },
            _ => {
                return self.unexpected(
                    "a value",
                    "write a column, a `:parameter`, a literal or a function call",
                );
            }
        };
        Ok(Expr { kind, span })
    }
}

/// Lit le texte d'un littéral `interval` : `<n> <unité>`, un entier non signé,
/// une espace et une unité. Rend la durée en microsecondes ; `None` pour toute autre
/// forme, ou si la durée ne tient pas dans 64 bits.
fn interval_micros(text: &str) -> Option<i64> {
    let (n, unit) = text.split_once(' ')?;
    if n.is_empty() || n.len() > 18 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let per: i64 = match unit {
        "second" | "seconds" => 1_000_000,
        "minute" | "minutes" => 60_000_000,
        "hour" | "hours" => 3_600_000_000,
        "day" | "days" => 86_400_000_000,
        _ => return None,
    };
    n.parse::<i64>().ok()?.checked_mul(per)
}

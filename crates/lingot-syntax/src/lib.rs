//! lingot-syntax : analyse lexicale et syntaxique des fichiers `.lingot` et
//! des gabarits, AST avec positions, erreurs E01xx.
//!
//! Les analyseurs sont écrits à la main, en descente récursive : c'est ce qui
//! permet des erreurs précises avec une correction proposée.

pub mod ast;
pub mod diag;
pub mod highlight;
pub mod json;
pub mod lexer;
pub mod parser;
pub mod template;

pub use diag::{Diagnostic, Span};
pub use parser::{parse_source, parse_source_full};
pub use template::{parse_template, parse_template_with};

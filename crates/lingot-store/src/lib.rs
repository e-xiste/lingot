//! lingot-store : stockage sur redb. Encodage des lignes et des clés, tables,
//! index, contraintes, cascade, compteurs, journal d'annulation, import CSV.

pub mod backup;
pub mod codec;
pub mod counts;
pub mod db;
pub mod export;
pub mod filedir;
pub mod format;
pub mod geo;
pub mod grams;
pub mod import;
pub mod lock;
pub mod migrate;
pub mod objects;
pub mod rows;
pub mod schema;
pub mod search;
pub mod tz;
mod unibase;
pub mod value;
pub mod wal;

pub use codec::{KeyCol, RowLayout, encode_key_part, encode_text_prefix, prefix_end};
pub use db::{Author, ReadTx, Reader, Store, StoreError, WriteTx};
pub use format::DATA_FORMAT;
pub use rows::{WriteError, delete_row, insert_row, update_row};
pub use schema::{ChildRef, ColumnDef, DefaultKind, IndexDef, OnDelete, Schema, TableDef};
pub use value::{ColType, FileKind, FileValue, Value};

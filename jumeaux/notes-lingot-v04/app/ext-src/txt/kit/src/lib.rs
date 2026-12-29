//! lingot-kit: the glue of a Lingot extension module.
//!
//! Write ordinary Rust functions, then list them once with the types of
//! their `extern function` declarations:
//!
//! ```ignore
//! use lingot_kit::{File, Json};
//!
//! fn quote(base_cents: i64, nights: i64, season: &str) -> i64 { /* ... */ 0 }
//! fn parse_feed(doc: &[u8]) -> Option<Json> { /* ... */ None }
//! fn to_csv(doc: &str) -> File { File::new("export.csv", "a,b\r\n") }
//!
//! lingot_kit::export! {
//!     fn quote(base_cents: int, nights: int, season: text) -> int;
//!     fn parse_feed(doc: file) -> json;
//!     fn to_csv(doc: json) -> file;
//! }
//! ```
//!
//! | Lingot type          | Rust argument | Rust result                              |
//! |----------------------|---------------|------------------------------------------|
//! | `int`, `decimal`     | `i64`         | `i64` (a decimal is scaled: 12.50 at scale 2 is 1250) |
//! | `bool`               | `bool`        | `bool`                                   |
//! | `text`               | `&str`        | `String`, `&str`, or `Option` of them    |
//! | `json`               | `&str`        | `Json`, or `Option<Json>`                |
//! | `file`               | `&[u8]`       | `File`, or `Option<File>`                |
//!
//! `None` is `null` in the action. A module has no clock, no randomness, no
//! file and no network: every call gets a fresh instance and only its
//! arguments. A panic stops the call (`extension_failed`); the action is
//! undone.
//!
//! Every exported function is therefore pure, with nothing more to declare:
//! same arguments, same result. A function of plain values (no `file`) is
//! also called by a view, once per rendered row:
//! `select quote(l.base_cents, 2, l.season) as price from listings l ...`.
//! Keep such a function short: all the calls of one read share
//! `[extensions] view_fuel`. A `static` keeps nothing from a row to the
//! next. A panic on one row fails the whole read.
//!
//! The calling convention, for a module written without this kit (any
//! language compiled to `wasm32-unknown-unknown`): the module exports
//! `memory` and `lingot_alloc(i32) -> i32`, imports nothing and has no start
//! function. `int` and `decimal` are an `i64`; `bool` an `i32` (0 or 1);
//! `text`, `json` and `file` arguments are two `i32` (address, length) of
//! bytes Lingot wrote at the address `lingot_alloc(length)` returned. A
//! `text`, `json` or `file` result is an `i64`: address << 32 | length,
//! address 0 for `null`. A `file` result is the file name, a line feed, then
//! the content.

pub mod csv;
pub mod json;

/// A JSON document, as text. Lingot checks it (valid, no duplicate key,
/// size); a document it refuses fails the call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Json(pub String);

impl From<String> for Json {
    fn from(s: String) -> Json {
        Json(s)
    }
}

impl From<&str> for Json {
    fn from(s: &str) -> Json {
        Json(s.to_string())
    }
}

impl From<json::Value> for Json {
    fn from(v: json::Value) -> Json {
        Json(v.to_string())
    }
}

/// A file a function returns: a display name and the content. Lingot cleans
/// the name (last path segment, no control character, 255 characters;
/// `framed` already keeps no more) and
/// recognises the type from the first bytes of the content, never from the
/// name. An empty content fails the call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl File {
    pub fn new(name: impl Into<String>, bytes: impl Into<Vec<u8>>) -> File {
        File {
            name: name.into(),
            bytes: bytes.into(),
        }
    }

    /// The form Lingot reads: the name on the first line, then the content.
    /// The name line keeps the last 1024 characters of the name (its end
    /// carries the extension), within 4096 bytes: Lingot keeps no more, and
    /// refuses a longer name line. Report 84, m8: 1024, as the runtime.
    pub fn framed(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.name.len().min(1024) + 1 + self.bytes.len());
        let kept: Vec<char> = self.name.chars().filter(|c| *c != '\n' && *c != '\r').collect();
        let mut from = kept.len().saturating_sub(1024);
        while kept[from..].iter().map(|c| c.len_utf8()).sum::<usize>() > 4096 {
            from += 1;
        }
        out.extend(kept[from..].iter().collect::<String>().bytes());
        out.push(b'\n');
        out.extend_from_slice(&self.bytes);
        out
    }
}

/// The boundary itself. Used by `export!`; nothing here is for a module's
/// own code.
#[doc(hidden)]
pub mod abi {
    use super::{File, Json};

    /// Reserves `len` bytes in the module memory; Lingot writes one
    /// argument there.
    pub fn alloc(len: u32) -> u32 {
        let mut buf = Vec::<u8>::with_capacity(len.max(1) as usize);
        let ptr = buf.as_mut_ptr();
        // The area now belongs to the call: `bytes` takes it back.
        std::mem::forget(buf);
        ptr as u32
    }

    /// Takes back an argument Lingot wrote.
    ///
    /// # Safety
    ///
    /// `ptr` and `len` are a pair Lingot passes for one `text`, `json` or
    /// `file` argument: an area returned by `alloc(len)`, filled with `len`
    /// bytes, taken back once.
    pub unsafe fn bytes(ptr: u32, len: u32) -> Vec<u8> {
        // SAFETY: the area comes from `alloc`, so from a `Vec<u8>` of
        // capacity `max(len, 1)`, and the host wrote `len` bytes in it.
        // This is the only `unsafe` operation of the kit: WebAssembly gives
        // a module its arguments as addresses in its own memory, and no
        // safe API turns an address back into a buffer.
        unsafe { Vec::from_raw_parts(ptr as *mut u8, len as usize, len.max(1) as usize) }
    }

    /// Takes back a `text` or `json` argument. Lingot only passes valid
    /// UTF-8; a faulty host gets an empty text, never an invalid `String`.
    ///
    /// # Safety
    ///
    /// As `bytes`.
    pub unsafe fn text(ptr: u32, len: u32) -> String {
        // SAFETY: the caller's contract is the one of `bytes`.
        String::from_utf8(unsafe { bytes(ptr, len) }).unwrap_or_default()
    }

    /// Hands a result to Lingot: the area stays in the module memory until
    /// the end of the call, when Lingot reads it and drops the instance.
    pub fn give(bytes: Vec<u8>) -> i64 {
        let bytes = bytes.into_boxed_slice();
        let len = bytes.len() as u64;
        let ptr = Box::leak(bytes).as_ptr() as u64;
        ((ptr << 32) | len) as i64
    }

    /// `null`.
    pub const NULL: i64 = 0;

    /// What a function declared `returns text` may return.
    pub trait TextRet {
        fn wire(self) -> i64;
    }
    impl TextRet for String {
        fn wire(self) -> i64 {
            give(self.into_bytes())
        }
    }
    impl TextRet for &str {
        fn wire(self) -> i64 {
            give(self.as_bytes().to_vec())
        }
    }
    impl<T: TextRet> TextRet for Option<T> {
        fn wire(self) -> i64 {
            self.map_or(NULL, T::wire)
        }
    }

    /// What a function declared `returns json` may return.
    pub trait JsonRet {
        fn wire(self) -> i64;
    }
    impl JsonRet for Json {
        fn wire(self) -> i64 {
            give(self.0.into_bytes())
        }
    }
    impl JsonRet for super::json::Value {
        fn wire(self) -> i64 {
            give(self.to_string().into_bytes())
        }
    }
    impl<T: JsonRet> JsonRet for Option<T> {
        fn wire(self) -> i64 {
            self.map_or(NULL, T::wire)
        }
    }

    /// What a function declared `returns file` may return.
    pub trait FileRet {
        fn wire(self) -> i64;
    }
    impl FileRet for File {
        fn wire(self) -> i64 {
            give(self.framed())
        }
    }
    impl<T: FileRet> FileRet for Option<T> {
        fn wire(self) -> i64 {
            self.map_or(NULL, T::wire)
        }
    }
}

/// Exports functions of the module to Lingot. One line per `extern
/// function` of the application, with the same names and the same types;
/// the Rust function of that name, in the same scope, does the work.
///
/// Any name works, `read`, `write` or `free` included: the plain export
/// exists in the WebAssembly module only, so `cargo test` runs the Rust
/// functions natively without touching the C library.
#[macro_export]
macro_rules! export {
    ($(fn $name:ident ( $($arg:ident : $ty:ident),* $(,)? ) -> $ret:ident ;)*) => {
        #[doc(hidden)]
        #[allow(dead_code)]
        mod __lingot_exports {
            /// The allocator Lingot writes arguments with.
            #[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
            pub extern "C" fn lingot_alloc(len: u32) -> u32 {
                $crate::abi::alloc(len)
            }
            $( $crate::__lingot_export_one! { $name [ $($arg : $ty,)* ] [] [] $ret } )*
        }
    };
}

/// One exported function: walks the declared parameters, building the
/// WebAssembly parameter list and the arguments of the Rust call. Each
/// step is its own expansion, so the `len` it introduces is its own.
#[doc(hidden)]
#[macro_export]
macro_rules! __lingot_export_one {
    ($name:ident [] [$($params:tt)*] [$($args:tt)*] $ret:ident) => {
        /// # Safety
        ///
        /// Called by Lingot only, with the pairs it wrote through
        /// `lingot_alloc`.
        // Exported under its plain name in the WebAssembly module only: in
        // a native test binary, a function named `read`, `write`, `free`
        // or `memcpy` would replace the one of the C library for the whole
        // process, and `cargo test` would crash before the first test.
        #[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
        pub unsafe extern "C" fn $name($($params)*) -> $crate::__lingot_wire!($ret) {
            $crate::__lingot_ret!($ret, super::$name($($args)*))
        }
    };
    ($name:ident [$a:ident : int, $($rest:tt)*] [$($params:tt)*] [$($args:tt)*] $ret:ident) => {
        $crate::__lingot_export_one! { $name [$($rest)*] [$($params)* $a: i64,] [$($args)* $a,] $ret }
    };
    ($name:ident [$a:ident : decimal, $($rest:tt)*] [$($params:tt)*] [$($args:tt)*] $ret:ident) => {
        $crate::__lingot_export_one! { $name [$($rest)*] [$($params)* $a: i64,] [$($args)* $a,] $ret }
    };
    ($name:ident [$a:ident : bool, $($rest:tt)*] [$($params:tt)*] [$($args:tt)*] $ret:ident) => {
        $crate::__lingot_export_one! { $name [$($rest)*] [$($params)* $a: i32,] [$($args)* $a != 0,] $ret }
    };
    ($name:ident [$a:ident : text, $($rest:tt)*] [$($params:tt)*] [$($args:tt)*] $ret:ident) => {
        $crate::__lingot_export_one! { $name [$($rest)*] [$($params)* $a: u32, len: u32,]
            // SAFETY: a pair Lingot passes for this argument.
            [$($args)* &unsafe { $crate::abi::text($a, len) },] $ret }
    };
    ($name:ident [$a:ident : json, $($rest:tt)*] [$($params:tt)*] [$($args:tt)*] $ret:ident) => {
        $crate::__lingot_export_one! { $name [$($rest)*] [$($params)* $a: u32, len: u32,]
            // SAFETY: a pair Lingot passes for this argument.
            [$($args)* &unsafe { $crate::abi::text($a, len) },] $ret }
    };
    ($name:ident [$a:ident : file, $($rest:tt)*] [$($params:tt)*] [$($args:tt)*] $ret:ident) => {
        $crate::__lingot_export_one! { $name [$($rest)*] [$($params)* $a: u32, len: u32,]
            // SAFETY: a pair Lingot passes for this argument.
            [$($args)* &unsafe { $crate::abi::bytes($a, len) },] $ret }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __lingot_wire {
    (bool) => {
        i32
    };
    ($other:ident) => {
        i64
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __lingot_ret {
    (int, $e:expr) => {{
        let v: i64 = $e;
        v
    }};
    (decimal, $e:expr) => {{
        let v: i64 = $e;
        v
    }};
    (bool, $e:expr) => {{
        let v: bool = $e;
        v as i32
    }};
    (text, $e:expr) => {
        $crate::abi::TextRet::wire($e)
    };
    (json, $e:expr) => {
        $crate::abi::JsonRet::wire($e)
    };
    (file, $e:expr) => {
        $crate::abi::FileRet::wire($e)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_framed_by_its_name_line() {
        assert_eq!(File::new("a.csv", "x,y\r\n").framed(), b"a.csv\nx,y\r\n");
        // A name never holds the separator.
        assert_eq!(File::new("a\nb.csv", "x").framed(), b"ab.csv\nx");
    }

    /// Report 63, m1: a name longer than Lingot keeps is cut here, to its
    /// last characters, instead of failing the call. Changed on December 24,
    /// 2026 (report 84, m8): 1024 characters within 4096 bytes, not 255.
    #[test]
    fn a_long_name_keeps_its_last_1024_characters() {
        let name = "\u{1F600}".repeat(1100) + ".csv";
        let framed = File::new(name, "x").framed();
        let line = std::str::from_utf8(&framed[..framed.len() - 2]).unwrap();
        assert_eq!(line.chars().count(), 1024);
        assert!(line.ends_with(".csv"));
        assert!(line.len() <= 4096);
        let short = File::new("a".repeat(300), "x").framed();
        assert_eq!(short.len(), 300 + 2);
    }

    fn read(doc: &[u8]) -> Option<Json> {
        (!doc.is_empty()).then(|| Json::from("{}"))
    }
    fn write(n: i64) -> i64 {
        n + 1
    }
    fn free(doc: &str) -> File {
        File::new("a.txt", doc)
    }
    fn memcpy(flag: bool) -> bool {
        !flag
    }

    // Report 63, M3: these names are functions of the C library. Exported
    // with `no_mangle` in a native binary, they replaced them, and this
    // test binary died (SIGABRT, stack overflow) before running a test.
    crate::export! {
        fn read(doc: file) -> json;
        fn write(n: int) -> int;
        fn free(doc: json) -> file;
        fn memcpy(flag: bool) -> bool;
    }

    #[test]
    fn functions_named_like_the_c_library_run_natively() {
        assert_eq!(read(b"a,b"), Some(Json::from("{}")));
        assert_eq!(read(b""), None);
        assert_eq!(write(1), 2);
        assert_eq!(free("x").bytes, b"x");
        assert!(memcpy(false));
        // The file and the allocator of the process still work.
        let path = std::env::temp_dir().join(format!("lingot-kit-m3-{}", std::process::id()));
        std::fs::write(&path, vec![7u8; 100_000]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap().len(), 100_000);
        std::fs::remove_file(&path).unwrap();
    }
}

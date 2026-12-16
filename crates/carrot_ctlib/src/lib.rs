//! Compiled package libraries: the `.ctlib` format (`spec/ctlib.md`).
//!
//! A `.ctlib` holds one package: its modules' source, a symbol index of what each module declares, and the package's
//! interface and implementation hashes. The compiler opens one without deserializing it ([`format`]). The embedded
//! standard library is one (`std.ctlib`, built by `carrot_query`'s build script from `std/src`).

pub mod ast_codec;
pub mod codec;
pub mod diag_codec;
pub mod format;
pub mod index;
pub mod tir_codec;

pub use format::{Error, Library, LibraryData, LibraryFile, ModuleData, SymbolKind};
pub use index::{Visibility, index_module, index_module_with, package_hashes, private_body_spans};

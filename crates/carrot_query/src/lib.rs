//! The query-based compiler library (`spec/query.md`): file texts in, diagnostics and typed programs out, with
//! everything an edit cannot affect reused. The command line and a language server share it.
//!
//! ```text
//! Db::open / Db::from_files      the inputs: a package on disk, or files in memory
//! db.set_file(path, text)        an edit
//! db.analyze()                   parse -> declare -> check bodies -> memory checks -> compile-time evaluation
//! ```
//!
//! The crate sits beside the compiler stages, not inside them: it depends on `carrot_syntax`, `carrot_sema`,
//! `carrot_check`, and `carrot_interp`, never on code generation, so a tool that wants the checker does not link
//! LLVM.

pub mod api;
pub mod config;
mod db;
pub mod features;
mod follow_on;
mod keep;
pub mod lockfile;
mod memory;
pub mod navigate;
pub mod package;
pub mod platform;
mod reparse;
pub mod semver;
mod stats;
pub mod workspace;

pub use api::{
    Convention, DefinitionKind, ExprFacts, FunctionOwnership, ItemSignature, LocalUse, Location, Member, MoveEvent,
    OwnedLocal, Ownership, OwnershipEventInfo, OwnershipEventKind, ParamInfo, Resolution, StmtInfo, StmtKind,
    SyntaxTree, Trivia, TriviaKind, Typed, function_ownership,
};
pub use carrot_sema::library;
pub use carrot_sema::{Edition, EntryMode, ITERATOR_ADAPTER_FNS, ITERATOR_ITEM_FNS, ITERATOR_NUMBER_FNS};
pub use db::{Analysis, Budget, CancelHandle, Cancelled, Db, Layer, Libraries, Options, Parsed, env_jobs};
pub use navigate::{CallSite, FunctionInfo, LocalInfo, MatchCases, ModuleInfo, Occurrence, PackageInfo, TestInfo};
pub use stats::{Counters, PhaseTimings, RevisionStats};

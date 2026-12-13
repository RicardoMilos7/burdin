//! The package resolver (`spec/packages.md`): git dependencies, `carrot.lock`, and `carrot add`.
//!
//! ```text
//! resolve::sync(dir, locked)   before a build: resolve the graph, then write carrot.lock or report it stale
//! add::add(request)            `carrot add`: edit carrot.toml, resolve, and write both files
//! git::{resolve, checkout}     the git cache under the Carrot home
//! archive::package(dir)        `carrot package`: the package's reproducible archive (PKG20-PKG22)
//! vendor::vendor(dir)          `carrot vendor`: the git packages copied into vendor/ for --offline builds (PKG23)
//! ```
//!
//! The manifest parser and the lockfile format live in `carrot_query`, whose package loader reads a git
//! dependency from the checkout `carrot.lock` pins; this crate is the part that fetches and writes. It never links
//! LLVM, and it runs no tool but `git`.

pub mod add;
pub mod archive;
pub mod audit;
pub mod cache;
pub mod deny;
pub mod git;
pub mod metadata;
pub mod registry;
pub mod resolve;
pub mod semver_check;
pub mod solver;
pub mod source;
pub mod tree;
pub mod unsafe_report;
pub mod update;
pub mod vendor;
pub use carrot_sha256 as sha256;

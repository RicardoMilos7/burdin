//! The official packages' public API, read from their sources (`spec/lsp.md`, LS12; `spec/packages.md`, PKG15).
//!
//! The official packages are part of the standard library's surface: a file reaches one with `use json`, with no
//! `[dependencies]` entry and without the package joining the build until something imports it. Completion may
//! therefore ask about a package the package's graph does not have, and it must see the whole public API the compiler
//! would load, the root module's re-exports included. This index parses every official package once per session; a path or git
//! dependency is not indexed, because it is reachable only through the manifest the package already declares.

use crate::index::{FileIndex, Item, Kind};
use burdin_diag::{Diagnostics, FileId};
use burdin_query::package;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

/// The public API of every official package this compiler ships.
pub struct OfficialIndex {
    packages: BTreeMap<String, OfficialPackage>,
}

/// One official package's root API.
pub struct OfficialPackage {
    /// The items the package root exports: its own public top-level items, then the ones its `use` declarations
    /// re-export (every one but a `priv use`), in declaration order. A name is listed once.
    pub items: Vec<Item>,
    /// The module names reachable after `crypto.`, for completion: every top-level module and the aliases the root
    /// re-exports (`use hash as h`).
    pub modules: Vec<String>,
    /// The package's root file, spelled as the databases spell it (`src/<name>.bd` or `src/lib.bd`).
    root_file: String,
    /// The derives the package root exports (`derive Args`), each with the other exported names its body uses: a
    /// derive's body resolves its names where it is applied (`spec/reflection.md`, RFL8), so applying `Args` needs
    /// `Command` imported too.
    pub derives: Vec<(Item, Vec<String>)>,
}

impl OfficialIndex {
    /// Indexes every official package. A package that cannot be read is left out: completion still answers for the
    /// others, and a build reports the error.
    pub fn load() -> OfficialIndex {
        let mut packages = BTreeMap::new();
        for name in package::official_names() {
            let Ok(dir) = package::official_dir(&name) else { continue };
            if let Some(package) = index_package(&name, &dir) {
                packages.insert(name, package);
            }
        }
        OfficialIndex { packages }
    }

    pub fn get(&self, name: &str) -> Option<&OfficialPackage> {
        self.packages.get(name)
    }

    pub fn packages(&self) -> impl Iterator<Item = (&str, &OfficialPackage)> {
        self.packages.iter().map(|(name, package)| (name.as_str(), package))
    }

    /// Whether `file` is `name`'s root module: the file `use <name>` resolves to. A local module or another dependency
    /// that happens to share the name is not.
    pub fn is_root(&self, name: &str, file: &str) -> bool {
        self.packages.get(name).is_some_and(|package| package.root_file == file)
    }
}

fn index_package(name: &str, dir: &Path) -> Option<OfficialPackage> {
    let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let modules = package::discover_modules_under(&dir.join("src")).ok()?;
    let mut files: BTreeMap<Vec<String>, std::path::PathBuf> = BTreeMap::new();
    for module in modules {
        files.insert(module.path, module.file);
    }
    // Other packages reach this one with `use <package>`: `src/<package>.bd`, then `src/lib.bd` (PKG2).
    let root = files
        .keys()
        .find(|path| path.len() == 1 && (path[0] == name || path[0] == "lib"))
        .cloned()
        .unwrap_or_else(|| vec![name.to_string()]);
    let root_file = package::source_path_text(files.get(&root)?);
    let mut indexes: BTreeMap<Vec<String>, Rc<FileIndex>> = BTreeMap::new();
    for (path, file) in &files {
        let Ok(text) = std::fs::read_to_string(file) else { continue };
        let mut diagnostics = Diagnostics::default();
        let ast = burdin_syntax::parse(FileId(0), &text, &mut diagnostics);
        indexes.insert(path.clone(), Rc::new(FileIndex::new(&ast, &text)));
    }
    // Every module is reachable by its path (`crypto.hash`); the root's module aliases are added below.
    let modules: Vec<String> =
        files.keys().filter(|path| path.len() == 1 && **path != root).map(|path| path[0].clone()).collect();
    let mut builder = Builder {
        indexes: &indexes,
        root: &root,
        items: Vec::new(),
        modules,
        seen: BTreeSet::new(),
        derives: Vec::new(),
    };
    builder.root();
    let Builder { items, modules, derives, .. } = builder;
    // The exported names a derive's body uses.
    let derives = derives
        .into_iter()
        .map(|(module, derive)| {
            let mut needs: Vec<String> = Vec::new();
            if let Some(ix) = indexes.get(&module) {
                for tok in ix.tokens.iter().filter(|t| derive.span.0 <= t.lo && t.hi <= derive.span.1) {
                    if let Some(name) = tok.ident()
                        && name != derive.name
                        && !needs.iter().any(|n| n == name)
                        && items.iter().any(|i| i.name == name && i.kind.is_type())
                    {
                        needs.push(name.to_string());
                    }
                }
            }
            (derive, needs)
        })
        .collect();
    Some(OfficialPackage { items, modules, root_file, derives })
}

/// Resolves a package's exported API from its syntax index, following the root module's re-exports: its `use`
/// declarations that are not `priv use`.
struct Builder<'a> {
    indexes: &'a BTreeMap<Vec<String>, Rc<FileIndex>>,
    root: &'a [String],
    items: Vec<Item>,
    modules: Vec<String>,
    seen: BTreeSet<String>,
    /// The derives exported, with the module that declares each.
    derives: Vec<(Vec<String>, Item)>,
}

impl Builder<'_> {
    /// Adds the root module's own public items and everything it re-exports.
    fn root(&mut self) {
        let Some(ix) = self.indexes.get(self.root) else { return };
        let (items, uses) = (ix.items.clone(), ix.uses.clone());
        for item in items.iter().filter(|item| item.parent.is_none()) {
            self.push(item);
            if item.kind == Kind::Derive && !item.is_priv {
                self.derives.push((self.root.to_vec(), item.clone()));
            }
        }
        // A derive shares its name with its interface, which the items list once; the derives are kept apart.
        for u in uses.iter().filter(|u| !u.is_priv) {
            let path: Vec<String> = u.path.iter().map(|(segment, _)| segment.clone()).collect();
            let names: Vec<(Vec<String>, String)> = if u.items.is_empty() {
                match path.split_last() {
                    Some((last, module)) if u.alias.is_none() => vec![(module.to_vec(), last.clone())],
                    _ => Vec::new(),
                }
            } else {
                u.items.iter().map(|(name, _)| (path.clone(), name.clone())).collect()
            };
            for (module, name) in names {
                if let Some(derive) = self.indexes.get(&module).and_then(|ix| {
                    ix.items.iter().find(|i| i.kind == Kind::Derive && !i.is_priv && i.name == name).cloned()
                }) && !self.derives.iter().any(|(_, d)| d.name == derive.name)
                {
                    self.derives.push((module, derive));
                }
            }
        }
        for u in uses.iter().filter(|u| !u.is_priv) {
            let path: Vec<String> = u.path.iter().map(|(segment, _)| segment.clone()).collect();
            if !u.items.is_empty() {
                for (name, _) in &u.items {
                    if let Some(item) = self.resolve(&path, name, &mut BTreeSet::new()) {
                        self.push(&item);
                    }
                }
            } else if let Some((alias, _)) = &u.alias {
                if self.indexes.contains_key(&path) && !self.modules.iter().any(|module| module == alias) {
                    self.modules.push(alias.clone());
                }
            } else if self.indexes.contains_key(&path) {
                if let Some(last) = path.last()
                    && !self.modules.iter().any(|module| module == last)
                {
                    self.modules.push(last.clone());
                }
            } else if let Some((name, module)) = path.split_last()
                && let Some(item) = self.resolve(module, name, &mut BTreeSet::new())
            {
                self.push(&item);
            }
        }
    }

    fn push(&mut self, item: &Item) {
        if item.is_priv
            || item.name.starts_with("__")
            || matches!(item.kind, Kind::Impl | Kind::Test | Kind::Method | Kind::Field | Kind::Variant)
        {
            return;
        }
        if self.seen.insert(item.name.clone()) {
            self.items.push(item.clone());
        }
    }

    /// The public item `name` a module exports, directly or, for the root module, through its re-exports. `visiting`
    /// stops a cycle of re-exports from recursing forever.
    fn resolve(&self, module: &[String], name: &str, visiting: &mut BTreeSet<Vec<String>>) -> Option<Item> {
        if !visiting.insert(module.to_vec()) {
            return None;
        }
        let ix = self.indexes.get(module)?;
        if let Some(item) = ix.items.iter().find(|item| item.parent.is_none() && !item.is_priv && item.name == name) {
            return Some(item.clone());
        }
        if module != self.root {
            return None;
        }
        for u in ix.uses.iter().filter(|u| !u.is_priv) {
            let path: Vec<String> = u.path.iter().map(|(segment, _)| segment.clone()).collect();
            if u.items.iter().any(|(imported, _)| imported == name)
                && let Some(item) = self.resolve(&path, name, visiting)
            {
                return Some(item);
            }
            if u.items.is_empty()
                && u.alias.is_none()
                && let Some((last, parent)) = path.split_last()
                && last == name
                && let Some(item) = self.resolve(parent, name, visiting)
            {
                return Some(item);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_official_package_exports_its_reexported_api() {
        if package::official_names().is_empty() {
            return;
        }
        let index = OfficialIndex::load();
        let json = index.get("json").expect("json is an official package");
        for name in ["from_str", "to_string", "to_string_pretty"] {
            assert!(json.items.iter().any(|item| item.name == name), "json does not export `{name}`");
        }
        // A package whose root is only `use` declarations: the items and the modules are both reachable.
        let crypto = index.get("crypto").expect("crypto is an official package");
        for name in ["HashAlg", "Sha256", "CryptoError", "hmac"] {
            assert!(crypto.items.iter().any(|item| item.name == name), "crypto does not export `{name}`");
        }
        assert!(crypto.modules.iter().any(|module| module == "hash"), "{:?}", crypto.modules);
        let http = index.get("http").expect("http is an official package");
        assert!(http.items.iter().any(|item| item.name == "Client"));
        assert!(index.get("completion").is_none());
        assert!(index.is_root("json", &json.root_file));
    }
}

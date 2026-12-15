//! Compiled libraries on disk (`spec/ctlib.md`, CL11-CL14): which packages of a program are libraries, in what order
//! they are checked, the key each one is stored under, and its `.ctlib` file.
//!
//! The libraries of a program form a chain: `std`, then each package after the ones it depends on. A package is
//! checked on top of the state its predecessors left, and its file holds the state after it, so the keys chain too:
//! a package's key covers its own text and the key before it.

use crate::std_cache;
use carrot_ctlib::codec::{Decoder, Encoder};
use carrot_ctlib::{LibraryData, LibraryFile, format};
use carrot_diag::{FileId, SourceMap};
use carrot_sha256::Sha256;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// What a package is to the build that reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Library {
    /// The embedded `std` or an official package: its sources come with the compiler.
    Bundled,
    /// A dependency of the program: a path, git, registry, or workspace package.
    Dependency,
    /// Checked with the program: the package being built, or one an editor changed.
    #[default]
    No,
}

/// A package as the chain sees it: everything that decides its key, and nothing that needs its syntax trees.
pub struct Described<'a> {
    pub name: &'a str,
    pub is_root: bool,
    pub library: Library,
    pub edition: crate::Edition,
    pub deps: &'a [(String, usize)],
    pub root_module: Option<usize>,
    /// Per module: its path, the path of its file, and its text.
    pub modules: Vec<(&'a [String], &'a str, &'a str)>,
}

/// The libraries of a program, in the order they are checked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chain {
    /// Indexes of the packages the chain was made from.
    pub order: Vec<usize>,
    /// The key of each one, in the same order: its own content and the key before it.
    pub keys: Vec<String>,
    /// The hash of each one's own content: its name, edition, dependencies, and modules.
    pub contents: Vec<String>,
}

/// The chain of `packages`. A package is in it when it is marked as a library and everything it depends on is. `std`
/// comes first, then the packages that come with the compiler, then the program's dependencies, each after the ones
/// it depends on and by name among those that could come next, so programs that use the same packages share them.
pub fn chain(packages: &[Described<'_>], traces: bool) -> Chain {
    // Functions are told apart by their qualified names, so two packages of one name cannot both be libraries.
    let unique = |name: &str| packages.iter().filter(|p| p.name == name).count() == 1;
    let candidate = |p: &Described<'_>| p.library != Library::No && !p.is_root && unique(p.name);
    let mut order: Vec<usize> = Vec::new();
    loop {
        let next = (0..packages.len())
            .filter(|&i| candidate(&packages[i]) && !order.contains(&i))
            .filter(|&i| packages[i].deps.iter().all(|(_, d)| order.contains(d)))
            .min_by_key(|&i| (packages[i].name != "std", packages[i].library, packages[i].name));
        let Some(next) = next else { break };
        order.push(next);
    }
    let mut keys: Vec<String> = Vec::with_capacity(order.len());
    let contents: Vec<String> = order.iter().map(|&i| content(&packages[i], packages)).collect();
    for content in &contents {
        let mut hasher = Sha256::new();
        match keys.last() {
            Some(previous) => hasher.update(previous.as_bytes()),
            None => {
                hasher.update(MAGIC);
                hasher.update(compiler_identity().as_bytes());
                hasher.update(carrot_tir::target::current().triple().as_bytes());
                hasher.update(&[u8::from(traces)]);
            }
        }
        hasher.update(content.as_bytes());
        keys.push(hasher.finish_hex());
    }
    Chain { order, keys, contents }
}

/// The format of the checked state in a library, part of every key.
const MAGIC: &[u8] = b"carrot-library-3\0";

/// The hash of what a package is: its name, edition, dependencies, and modules.
fn content(package: &Described<'_>, packages: &[Described<'_>]) -> String {
    let mut hasher = Sha256::new();
    let mut text = |part: &str| {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    };
    text(package.name);
    text(package.edition.as_str());
    text(&format!("{:?}", package.root_module));
    for (name, dep) in package.deps {
        text(name);
        text(packages[*dep].name);
    }
    for (path, file, source) in &package.modules {
        text(&path.join("."));
        text(file);
        text(&source.len().to_string());
        // The embedded `<std>` sources are compiled into the executable, whose identity is in the key.
        if !file.starts_with("<std>") {
            text(source);
        }
    }
    hasher.finish_hex()
}

/// Where the compiler keeps `file_name`, a file made from checked libraries. `None` when `CARROT_NO_STD_CACHE` turns
/// the cache off.
pub fn library_file(file_name: &str) -> Option<PathBuf> {
    (!std_cache::is_disabled()).then(|| std_cache::find(&format!("libraries/{file_name}")))
}

pub use std_cache::compiler_identity;

/// The file of the library `package` stored under `key`, when there is a whole one.
pub fn open(package: &str, key: &str) -> Option<LibraryFile> {
    let path = library_file(&format!("{}.ctlib", file_stem(package, key)))?;
    let file = LibraryFile::open(&path)?;
    mark_used(&path);
    Some(file)
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Notes that the cache file at `path` was used, in its modification time, at most once a day. [`prune`] reads it.
pub fn mark_used(path: &Path) {
    let age = std::fs::metadata(path).and_then(|meta| meta.modified()).ok().and_then(|time| time.elapsed().ok());
    if age.is_some_and(|age| age > DAY)
        && let Ok(file) = std::fs::File::options().append(true).open(path)
    {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// How many files of one package and kind the cache always keeps.
const KEPT: usize = 16;

/// Removes the files like `stored`, of the same package and extension, that no build used for a day, except the
/// [`KEPT`] used last. Another compiler, or another set of packages, would make them again.
fn prune(stored: &Path) {
    let kind = |path: &Path| {
        let (stem, extension) = path.file_name()?.to_str()?.rsplit_once('.')?;
        // `std-<key>.ctlib` and `std-<key>.code`, but `std-<key>-<hash>.a`.
        let hashes = if matches!(extension, "ctlib" | "code") { 1 } else { 2 };
        Some((stem.rsplitn(hashes + 1, '-').nth(hashes)?.to_string(), extension.to_string()))
    };
    let Some(entries) = stored.parent().and_then(|dir| std::fs::read_dir(dir).ok()) else { return };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let path = entry.path();
            (kind(&path).is_some() && kind(&path) == kind(stored)).then_some(())?;
            Some((entry.metadata().ok()?.modified().ok()?, path))
        })
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    for (used, path) in files.into_iter().skip(KEPT) {
        if used.elapsed().is_ok_and(|age| age > DAY) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The name, without its extension, of a file made from `package` under `key`.
pub fn file_stem(package: &str, key: &str) -> String {
    format!("{package}-{}", &key[..16.min(key.len())])
}

/// What a library was built from, and what it links (CL9).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inputs {
    /// The hash of its content ([`Chain::contents`]).
    pub content: String,
    /// Its interface hash (CL6).
    pub interface: String,
    /// Each file an `embed` read, by the path it was read at, and the SHA-256 of its contents. The files of the
    /// libraries before it in the chain are included: its state holds theirs.
    pub embedded: Vec<(String, String)>,
    /// The native libraries of the package's `[link]` tables on this target.
    pub link_libs: Vec<String>,
}

carrot_ctlib::codec_struct!(Inputs { content, interface, embedded, link_libs });

impl Inputs {
    /// The inputs of the library `package` stored under `key`, when there is one.
    pub fn of(package: &str, key: &str) -> Option<Inputs> {
        Inputs::decode(&open(package, key)?.section(format::INPUTS)?)
    }

    fn decode(bytes: &[u8]) -> Option<Inputs> {
        Decoder::decode(bytes, FileId(0)).ok()
    }

    /// Whether every embedded file still has the contents the library was built from.
    fn current(&self) -> bool {
        self.embedded.iter().all(|(path, hash)| content_hash(path).as_ref() == Some(hash))
    }
}

/// The SHA-256 of the file at `path`, when it can be read.
pub fn content_hash(path: &str) -> Option<String> {
    std::fs::read(path).ok().map(|bytes| carrot_sha256::hex(&bytes))
}

thread_local! {
    /// The checked states read or written on this thread, so a server that checks again does not read the files
    /// again. A state that stands for "not a library" is empty.
    static MEMO: RefCell<HashMap<String, (&'static [u8], Inputs)>> = RefCell::new(HashMap::new());
}

/// The checked state stored for `package` under `key`. It is empty when the package does not check as a library.
///
/// The bytes are kept for the rest of the run: function bodies are decoded from them when a program reaches them.
pub(crate) fn load_state(package: &str, key: &str) -> Option<&'static [u8]> {
    if std_cache::is_disabled() {
        return None;
    }
    if !MEMO.with(|memo| memo.borrow().contains_key(key)) {
        let mut file = open(package, key)?;
        let inputs = Inputs::decode(&file.section(format::INPUTS)?)?;
        let state: &'static [u8] = Box::leak(file.section(format::CHECKED)?.into_boxed_slice());
        MEMO.with(|memo| memo.borrow_mut().insert(key.to_string(), (state, inputs)));
    }
    MEMO.with(|memo| memo.borrow().get(key).filter(|(_, inputs)| inputs.current()).map(|(state, _)| *state))
}

/// Stores the library `package` of the chain under `key`: its modules, its hashes, its inputs, and `state`, what the
/// checker holds after it. Written to a temporary file and renamed into place, so a reader never sees half of it. A
/// failure is ignored; the next run checks the library again. Returns the state, kept for the rest of the run.
pub(crate) fn save(
    package: &crate::Package<'_>,
    key: &str,
    content: &str,
    sources: &SourceMap,
    embedded: &[String],
    state: Vec<u8>,
) -> &'static [u8] {
    let state: &'static [u8] = Box::leak(state.into_boxed_slice());
    let file_name = format!("{}.ctlib", file_stem(&package.name, key));
    let Some(path) = library_file(&file_name) else { return state };
    let mut modules = Vec::with_capacity(package.modules.len());
    for m in &package.modules {
        let file = sources.get(m.file);
        if file.path.starts_with("<std>") {
            // The compiler has `std`'s modules itself (CL10); the file only adds the state.
            continue;
        }
        let mut module = carrot_ctlib::index_module(m.path.clone(), file.path.clone(), file.text.to_string());
        module.syntax = Some(carrot_ctlib::ast_codec::encode_file(m.file, m.ast));
        modules.push(module);
    }
    let (interface_hash, implementation_hash) = carrot_ctlib::package_hashes(&modules);
    let inputs = Inputs {
        content: content.to_string(),
        interface: carrot_sha256::to_hex(&interface_hash),
        embedded: embedded.iter().filter_map(|path| Some((path.clone(), content_hash(path)?))).collect(),
        link_libs: package.link_libs.clone(),
    };
    MEMO.with(|memo| memo.borrow_mut().insert(key.to_string(), (state, inputs.clone())));
    let data = LibraryData {
        name: package.name.clone(),
        edition: package.edition.as_str().to_string(),
        root_module: package.root_module,
        key: key.to_string(),
        interface_hash,
        implementation_hash,
        modules,
        extra: vec![(format::INPUTS, Encoder::encode(FileId(0), &inputs)), (format::CHECKED, state.to_vec())],
    };
    let bytes = format::write(&data);
    let _ = store(&path, |staged| std::fs::write(staged, &bytes).map_err(|e| e.to_string()));
    state
}

/// Writes a file beside `path` with `write` and renames it into place, so a reader never sees half of it, and two
/// builds that write the same file at once both leave a whole one.
pub fn store(path: &Path, write: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let parent = path.parent().ok_or("the cache has no directory")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
    // The tool that writes the file may read its extension, so it stays last.
    let staged = path.with_file_name(format!(".{}-{serial}.{name}", std::process::id()));
    let result = write(&staged).and_then(|()| std::fs::rename(&staged, path).map_err(|e| e.to_string()));
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
        // On Windows a file another process has open cannot be replaced; it is the one this build would write.
        return if path.is_file() { Ok(()) } else { result };
    }
    prune(path);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cache_drops_old_files_and_keeps_the_ones_used_last() {
        let dir = std::env::temp_dir().join(format!("carrot-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, days: u32| {
            let path = dir.join(name);
            std::fs::write(&path, "x").unwrap();
            let file = std::fs::File::options().append(true).open(&path).unwrap();
            file.set_modified(SystemTime::now() - DAY * days).unwrap();
            path
        };
        let old: Vec<PathBuf> = (0..20).map(|i| file(&format!("std-{i:02}.ctlib"), i + 2)).collect();
        let other = file("json-00.ctlib", 90);
        let code = file("std-00.code", 90);
        mark_used(&old[19]);
        store(&dir.join("std-new.ctlib"), |staged| std::fs::write(staged, "x").map_err(|e| e.to_string())).unwrap();

        let left: Vec<usize> = (0..20).filter(|&i| old[i].is_file()).collect();
        let expected: Vec<usize> = (0..14).chain([19]).collect();
        assert_eq!(left, expected, "the new file, the one just used, and the 14 used last before them");
        assert!(other.is_file() && code.is_file(), "other packages and kinds are not counted");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

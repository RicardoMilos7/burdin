//! The artifact cache of a package's target directory (`spec/target.md`, TG1-TG10).
//!
//! `build`, `run`, and `test` of a package directory keep the executable they link under
//! `<package>/target/carrot/<profile>/<kind>/`, next to a fingerprint file that records every input the program was
//! built from and the hash of the executable. A later build whose inputs match, and whose executable still has the
//! recorded hash, copies that executable instead of running code generation and the linker again. The front end always
//! runs first, so diagnostics, build scripts, and compile-time evaluation happen exactly as they do without a cache.

use crate::build::compiler_fingerprint;
use crate::{CompileOptions, EntryMode, package::Workspace};
use carrot_diag::SourceMap;
use std::path::{Path, PathBuf};

/// Ordinary cache I/O failures allow an uncached build. Preserve Windows
/// ERROR_VIRUS_INFECTED and ERROR_VIRUS_DELETED so callers stop instead of retrying.
pub(crate) fn cache_result<T>(result: std::io::Result<T>) -> std::io::Result<Option<T>> {
    match result {
        Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(225 | 226)) => Err(e),
        other => Ok(other.ok()),
    }
}

/// The first line of every fingerprint file (TG3). A change to the format changes this line, so every older
/// fingerprint mismatches and its artifact is built again.
const FORMAT: &str = "carrot-artifact-v3";

/// The directory kind of a cacheable build, or `None` when the build is not cached (TG2). Only what `build`, `run`, and
/// `test` produce for a package directory is cached. A debug build writes sidecar files beside its executable (the PDB,
/// the Natvis file, the dSYM bundle), which a cached copy would leave behind. A build that writes `--emit` artifacts or
/// uses a PGO profile has outputs of its own. A bench or fuzz build is not a program the user runs again.
pub(crate) fn cached_kind(
    mode: EntryMode,
    debug: bool,
    emits: bool,
    pgo_use: bool,
    package: bool,
) -> Option<&'static str> {
    if debug || emits || pgo_use || !package {
        return None;
    }
    match mode {
        EntryMode::Build => Some("bin"),
        EntryMode::Test => Some("test"),
        EntryMode::Bench | EntryMode::Fuzz | EntryMode::Lint => None,
    }
}

/// One cacheable build: where its executable is kept and the fingerprint it must match.
pub(crate) struct Plan {
    /// The cached executable, `<dir>/<name><EXE_SUFFIX>`.
    pub(crate) exe: PathBuf,
    dir: PathBuf,
    /// Where the codegen units' objects are kept (TG11): `<profile>/objects/<kind>/`, beside the executable's directory.
    pub(crate) objects: PathBuf,
    name: String,
    /// Every input the program is built from, one per line, in a fixed order (TG3). A fingerprint file holds exactly
    /// this text followed by one `artifact` line.
    body: String,
    /// Rendered human warnings from this build, saved beside the fingerprint and replayed on a pre-front-end hit
    /// (`spec/target.md`, TG4; issue #1122).
    warnings: String,
}

impl Plan {
    /// A plan that keeps an executable named `name` in `dir`, with the given fingerprint body.
    pub(crate) fn new(dir: PathBuf, name: &str, body: String) -> Plan {
        let exe = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let objects = match dir.parent() {
            Some(profile) => profile.join("objects").join(dir.file_name().unwrap_or_default()),
            None => dir.join("objects"),
        };
        Plan { exe, dir, objects, name: name.to_string(), body, warnings: String::new() }
    }

    /// The plan for a build of the entry package, or `None` when the build is not cached (TG2). The inputs are the
    /// checked program's: the files the front end read, its build inputs, and the Rust shim libraries it links.
    pub(crate) fn for_build(
        loaded: &Workspace,
        files: &[(PathBuf, bool)],
        sources: &SourceMap,
        build_inputs: &[String],
        rust_libs: &[String],
        warnings: &str,
        options: &CompileOptions,
    ) -> Option<Plan> {
        // A build for another platform is not cached: its executable cannot be told from the host's by the
        // fingerprint's inputs, and the object cache (keyed by the triple) already saves the codegen
        // (`spec/cross-compilation.md`, XC9).
        if carrot_tir::target::is_cross() {
            return None;
        }
        let package_dir = loaded.packages.get(loaded.entry_package)?.dir.as_deref();
        let emits = options.emit.is_some() || options.emit_ir.is_some();
        let kind = cached_kind(
            options.mode,
            options.debug || options.profile.debug,
            emits,
            options.pgo_use.is_some(),
            package_dir.is_some(),
        )?;
        let package_dir = package_dir?.canonicalize().ok()?;
        let dir =
            carrot_query::workspace::target_dir(&package_dir).join("carrot").join(&options.profile.dir).join(kind);
        let body =
            fingerprint_body(loaded, files, sources, build_inputs, rust_libs, warnings, options, &package_dir, kind);
        let mut plan = Plan::new(dir, &loaded.stem, body);
        plan.warnings = warnings.to_string();
        Some(plan)
    }

    /// The text every input of the build is listed in.
    pub(crate) fn body(&self) -> &str {
        &self.body
    }

    /// Where what a relink needs is kept ([`crate::relink`]).
    pub(crate) fn relink_path(&self) -> PathBuf {
        self.dir.join(format!("{}.relink", self.name))
    }

    /// Whether the cached executable was built from exactly this plan's inputs and is still intact (TG3, TG7): the
    /// fingerprint file holds this body and an `artifact` line with the executable's SHA-256.
    pub(crate) fn is_fresh(&self) -> std::io::Result<bool> {
        let Ok(text) = std::fs::read_to_string(self.fingerprint_path()) else {
            return Ok(false);
        };
        let Some(rest) = text.strip_prefix(self.body.as_str()) else {
            return Ok(false);
        };
        let Some(recorded) = rest.strip_prefix("artifact ").and_then(|hash| hash.strip_suffix('\n')) else {
            return Ok(false);
        };
        Ok(match cache_result(std::fs::read(&self.exe))? {
            Some(bytes) => recorded == carrot_sha256::hex(&bytes),
            None => false,
        })
    }

    /// Where the linker writes a build before it is published (TG5), in the cache directory, which is created here. The
    /// process id keeps two builds apart. An error means the cache cannot be written at all.
    pub(crate) fn staging(&self) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        Ok(self.dir.join(format!("{}.staging-{}{}", self.name, std::process::id(), std::env::consts::EXE_SUFFIX)))
    }

    /// Publishes the staged executable as the cached one and records its fingerprint (TG5). The old fingerprint goes
    /// first, so it never vouches for the new executable. An ordinary rename failure means the caller
    /// uses it directly. A fingerprint that cannot be written is not an error; the next build simply links again.
    pub(crate) fn publish(&self, staged: &Path) -> std::io::Result<()> {
        let _ = std::fs::remove_file(self.fingerprint_path());
        std::fs::rename(staged, &self.exe)?;
        if self.warnings.is_empty() {
            let _ = std::fs::remove_file(self.warnings_path());
        } else {
            let _ = std::fs::write(self.warnings_path(), &self.warnings);
        }
        let Some(bytes) = cache_result(std::fs::read(&self.exe))? else {
            return Ok(());
        };
        let text = format!("{}artifact {}\n", self.body, carrot_sha256::hex(&bytes));
        let temp = self.dir.join(format!("{}.fingerprint.tmp-{}", self.name, std::process::id()));
        let written = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, self.fingerprint_path()));
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        Ok(())
    }

    fn fingerprint_path(&self) -> PathBuf {
        self.dir.join(format!("{}.fingerprint", self.name))
    }

    fn warnings_path(&self) -> PathBuf {
        self.dir.join(format!("{}.warnings", self.name))
    }
}

/// Result of a pre-front-end cache hit (`spec/target.md`, TG4; issue #1122).
pub(crate) struct FastHit {
    pub(crate) cached_exe: PathBuf,
    pub(crate) stem: String,
    pub(crate) warnings: String,
}

/// Checks whether a cacheable `build` or `run` of a package directory is already fresh before running the front end
/// (`spec/target.md`, TG4). Returns `Some(Ok(hit))` only when every input recorded in `<name>.fingerprint` —
/// compiler identity, settings, options, features, manifests, `src/` directory listings, source files, build inputs,
/// Rust libraries, warnings, and the cached executable — matches the current invocation and disk state.
pub(crate) fn try_fast_hit_bin(
    target: &Path,
    options: &CompileOptions,
    bin: Option<&str>,
) -> Option<Result<FastHit, (PathBuf, std::io::Error)>> {
    if !target.is_dir()
        || !target.join("carrot.toml").is_file()
        || carrot_tir::target::is_cross()
        || options.mode != EntryMode::Build
        || options.debug
        || options.profile.debug
        || options.emit.is_some()
        || options.emit_ir.is_some()
        || options.emit_deps.is_some()
        || options.pgo_use.is_some()
        || options.const_steps.is_some()
        || options.locked
        || crate::library::dir_is_library(target)
    {
        return None;
    }
    let package_dir = target.canonicalize().ok()?;
    let manifest_text = std::fs::read_to_string(package_dir.join("carrot.toml")).ok()?;
    let parsed_manifest = crate::package::parse_manifest_text(&manifest_text, &package_dir.join("carrot.toml")).ok()?;
    let stem = bin.map(str::to_string).unwrap_or(parsed_manifest.name);
    let dir = carrot_query::workspace::target_dir(&package_dir).join("carrot").join(&options.profile.dir).join("bin");
    let fp_path = dir.join(format!("{stem}.fingerprint"));
    let exe_path = dir.join(format!("{stem}{}", std::env::consts::EXE_SUFFIX));
    let lock_path = carrot_query::workspace::lock_dir(&package_dir).ok()?.join("carrot.lock");
    let has_lockfile = lock_path.is_file();
    if has_lockfile {
        // If `carrot.lock` was modified after the fingerprint was written, fall through so `sync_dependencies` can
        // check out any updated pins; `Plan::is_fresh` still skips relinking when the sources did not change (TG8).
        let lock_mtime = std::fs::metadata(&lock_path).ok()?.modified().ok()?;
        let fp_mtime = std::fs::metadata(&fp_path).ok()?.modified().ok()?;
        if lock_mtime > fp_mtime {
            return None;
        }
    } else if !parsed_manifest.deps.is_empty() || !parsed_manifest.dev_deps.is_empty() {
        // Without a lockfile, packages with dependencies must run `sync_dependencies` to resolve and write it (PKG8).
        return None;
    }
    let text = std::fs::read_to_string(&fp_path).ok()?;
    let mut lines = text.lines();

    // Header and fixed configuration lines must match in exact order.
    if lines.next()? != FORMAT {
        return None;
    }
    if lines.next()? != format!("compiler {}", compiler_fingerprint()) {
        return None;
    }
    if lines.next()? != format!("host {} {}", std::env::consts::OS, std::env::consts::ARCH) {
        return None;
    }
    if lines.next()? != format!("profile {}", options.profile.dir) {
        return None;
    }
    if lines.next()? != "kind bin" {
        return None;
    }
    if lines.next()? != format!("name {stem}") {
        return None;
    }
    if lines.next()? != format!("settings {}", options.profile.key()) {
        return None;
    }
    let expected_opts = format!(
        "options strip={} lto={} pgo-generate={} sanitize={}",
        options.strip,
        options.lto,
        options.pgo_generate,
        sanitizer_names(options.sanitize)
    );
    if lines.next()? != expected_opts {
        return None;
    }
    if lines.next()? != format!("features {}", feature_key(&options.features)) {
        return None;
    }
    for over in &options.profile.packages {
        let expected = format!(
            "package {} overflow-checks={:?} debug-assertions={:?}",
            over.package, over.overflow_checks, over.debug_assertions
        );
        if lines.next()? != expected {
            return None;
        }
    }
    for lib in options.link_libs {
        if lines.next()? != format!("link-lib {lib}") {
            return None;
        }
    }

    // Verify every file, directory listing, warning file, and finally the artifact itself.
    let mut warnings = String::new();
    let mut artifact_hash: Option<&str> = None;
    let mut manifest_count = 0usize;
    for line in lines {
        if let Some(rest) = line
            .strip_prefix("manifest ")
            .or_else(|| line.strip_prefix("source "))
            .or_else(|| line.strip_prefix("input "))
            .or_else(|| line.strip_prefix("build-script "))
        {
            if line.starts_with("manifest ") {
                manifest_count += 1;
                if manifest_count > 1 && !has_lockfile {
                    return None;
                }
            }
            let (hash, rel) = rest.split_once(' ')?;
            let path = resolve_rel(&package_dir, rel);
            // A declared input directory is hashed recursively by `build.rs`; fall through to the front end.
            if path.is_dir() || digest(&path) != hash {
                return None;
            }
        } else if let Some(rest) = line.strip_prefix("dir ") {
            let (hash, rel) = rest.split_once(' ')?;
            let path = resolve_rel(&package_dir, rel);
            if dir_bd_digest(&path) != hash {
                return None;
            }
        } else if line.starts_with("virtual ") {
            // Virtual in-memory modules (like the generated `features` module) depend solely on `features` + `manifest`.
        } else if let Some(rest) = line.strip_prefix("rust-lib ") {
            let (hash, lib) = rest.split_once(' ')?;
            if digest(Path::new(lib)) != hash {
                return None;
            }
        } else if let Some(w_hash) = line.strip_prefix("warnings ") {
            if w_hash != "none" {
                // Non-default diagnostic formats or custom limits/widths re-render via the front end.
                if options.diagnostics.format != carrot_diag::DiagnosticFormat::Human
                    || options.diagnostics.error_limit.is_some()
                    || options.diagnostics.width.is_some()
                {
                    return None;
                }
                let w_path = dir.join(format!("{stem}.warnings"));
                let w_text = std::fs::read_to_string(&w_path).ok()?;
                if carrot_sha256::hex(w_text.as_bytes()) != w_hash {
                    return None;
                }
                warnings = w_text;
            }
        } else {
            let hash = line.strip_prefix("artifact ")?;
            artifact_hash = Some(hash);
        }
    }
    let recorded = artifact_hash?;
    let exe_bytes = match cache_result(std::fs::read(&exe_path)) {
        Ok(bytes) => bytes?,
        Err(error) => return Some(Err((exe_path, error))),
    };
    if carrot_sha256::hex(&exe_bytes) != recorded {
        return None;
    }
    Some(Ok(FastHit { cached_exe: exe_path, stem, warnings }))
}

fn resolve_rel(package_dir: &Path, rel: &str) -> PathBuf {
    let p = Path::new(rel);
    if p.is_absolute() { p.to_path_buf() } else { package_dir.join(p) }
}

fn feature_key(req: &carrot_query::package::FeatureRequest) -> String {
    let mut items = req.items.clone();
    items.sort();
    items.dedup();
    format!("no_default={} all={} items={}", req.no_default_features, req.all_features, items.join(","))
}

/// SHA-256 of the sorted relative `.ct` paths under `src_dir`, so adding or removing a module file invalidates the
/// pre-front-end cache (`spec/target.md`, TG3-TG4).
fn dir_bd_digest(src_dir: &Path) -> String {
    let mut files = Vec::new();
    collect_bd_files(src_dir, src_dir, &mut files);
    files.sort();
    let mut hasher = carrot_sha256::Sha256::new();
    for f in &files {
        hasher.update(f.as_bytes());
        hasher.update(b"\n");
    }
    hasher.finish_hex()
}

fn collect_bd_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_bd_files(root, &path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("ct")
            && let Ok(rel) = path.strip_prefix(root)
        {
            out.push(rel.display().to_string().replace('\\', "/"));
        }
    }
}

/// The fingerprint body of one build (TG3): the format, the compiler's identity, the host, the profile and kind, the
/// executable's name, the flags that change code or linking, then every input in a fixed order. Each file is hashed
/// and named relative to the entry package when it is inside it.
#[allow(clippy::too_many_arguments)]
fn fingerprint_body(
    loaded: &Workspace,
    files: &[(PathBuf, bool)],
    sources: &SourceMap,
    build_inputs: &[String],
    rust_libs: &[String],
    warnings: &str,
    options: &CompileOptions,
    package_dir: &Path,
    kind: &str,
) -> String {
    let mut lines = vec![
        FORMAT.to_string(),
        format!("compiler {}", compiler_fingerprint()),
        format!("host {} {}", std::env::consts::OS, std::env::consts::ARCH),
        format!("profile {}", options.profile.dir),
        format!("kind {kind}"),
        format!("name {}", loaded.stem),
        format!("settings {}", options.profile.key()),
        format!(
            "options strip={} lto={} pgo-generate={} sanitize={}",
            options.strip,
            options.lto,
            options.pgo_generate,
            sanitizer_names(options.sanitize)
        ),
        format!("features {}", feature_key(&options.features)),
    ];
    for over in &options.profile.packages {
        lines.push(format!(
            "package {} overflow-checks={:?} debug-assertions={:?}",
            over.package, over.overflow_checks, over.debug_assertions
        ));
    }
    lines.extend(options.link_libs.iter().map(|lib| format!("link-lib {lib}")));
    for package in &loaded.packages {
        if let Some(dir) = &package.dir {
            let manifest = dir.join("carrot.toml");
            lines.push(format!("manifest {} {}", digest(&manifest), relative(package_dir, &manifest)));
            let src_dir = dir.join("src");
            if src_dir.is_dir() {
                lines.push(format!("dir {} {}", dir_bd_digest(&src_dir), relative(package_dir, &src_dir)));
            }
            let build_bd = dir.join("build.ct");
            if build_bd.is_file() {
                lines.push(format!("build-script {} {}", digest(&build_bd), relative(package_dir, &build_bd)));
            }
        }
    }
    for (id, file) in sources.iter() {
        // The embedded standard library has no file on disk; the compiler's identity covers it. Every other
        // in-memory module is hashed like a file it was read from: the generated `features` module changes with the
        // features a build enables, and that must change the fingerprint (`spec/packages.md`, PKG32).
        let is_embedded = files.get(id.0 as usize).is_some_and(|(_, embedded)| *embedded);
        if is_embedded && files.get(id.0 as usize).is_some_and(|(path, _)| path.starts_with("<std>")) {
            continue;
        }
        let hash = carrot_sha256::hex(file.text.as_bytes());
        let tag = if is_embedded { "virtual" } else { "source" };
        lines.push(format!("{tag} {hash} {}", relative(package_dir, Path::new(&file.path))));
    }
    for input in build_inputs {
        let path = Path::new(input);
        lines.push(format!("input {} {}", digest(path), relative(package_dir, path)));
    }
    for lib in rust_libs {
        // A system library is a name, not a file: it is recorded as missing and its name is the input.
        lines.push(format!("rust-lib {} {lib}", digest(Path::new(lib))));
    }
    let warnings_line = if warnings.is_empty() {
        "warnings none".to_string()
    } else {
        format!("warnings {}", carrot_sha256::hex(warnings.as_bytes()))
    };
    lines.push(warnings_line);
    let mut body = lines.join("\n");
    body.push('\n');
    body
}

/// The sanitizers a build instruments and links, comma-separated, or `none` (`spec/sanitizers.md`).
fn sanitizer_names(sanitize: carrot_codegen::Sanitizers) -> String {
    let enabled: Vec<&str> = [
        (sanitize.address, "address"),
        (sanitize.thread, "thread"),
        (sanitize.leak, "leak"),
        (sanitize.undefined, "undefined"),
        (sanitize.fuzzer, "fuzzer"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, name)| name)
    .collect();
    if enabled.is_empty() { "none".to_string() } else { enabled.join(",") }
}

/// The SHA-256 of a file's bytes, or `missing` when it cannot be read.
fn digest(path: &Path) -> String {
    match std::fs::read(path) {
        Ok(bytes) => carrot_sha256::hex(&bytes),
        Err(_) => "missing".to_string(),
    }
}

/// How the fingerprint of a build of the package in `package_dir` names `path`.
pub(crate) fn fingerprint_name(package_dir: &Path, path: &Path) -> Option<String> {
    Some(relative(&package_dir.canonicalize().ok()?, path))
}

/// The path as the fingerprint names it: relative to the entry package when inside it, otherwise absolute. The file
/// is resolved first, so two spellings of one path name it the same way.
fn relative(package_dir: &Path, path: &Path) -> String {
    let full = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    match full.strip_prefix(package_dir) {
        Ok(inside) => inside.display().to_string(),
        Err(_) => full.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory that is removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            let nanos =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let dir = std::env::temp_dir().join(format!("carrot-artifact-{tag}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("a scratch directory");
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_build_and_test_of_a_package_are_cached() {
        assert_eq!(cached_kind(EntryMode::Build, false, false, false, true), Some("bin"));
        assert_eq!(cached_kind(EntryMode::Test, false, false, false, true), Some("test"));
        assert_eq!(cached_kind(EntryMode::Bench, false, false, false, true), None, "bench builds are not cached");
        assert_eq!(cached_kind(EntryMode::Fuzz, false, false, false, true), None, "fuzz builds are not cached");
        assert_eq!(cached_kind(EntryMode::Build, true, false, false, true), None, "debug builds write sidecars");
        assert_eq!(cached_kind(EntryMode::Build, false, true, false, true), None, "--emit writes its own files");
        assert_eq!(cached_kind(EntryMode::Build, false, false, true, true), None, "a PGO use build reads a profile");
        assert_eq!(cached_kind(EntryMode::Build, false, false, false, false), None, "a one-file target has no target");
    }

    #[test]
    fn publishing_moves_the_staged_program_and_records_it() {
        let scratch = Scratch::new("publish");
        let plan = Plan::new(scratch.0.join("bin"), "app", "compiler x\n".to_string());
        assert!(!plan.is_fresh().unwrap(), "nothing is cached before the first build");
        let staged = plan.staging().expect("the cache directory is created");
        std::fs::write(&staged, b"program bytes").unwrap();
        plan.publish(&staged).expect("the staged program moves into place");
        assert!(!staged.exists(), "publishing moves the staged file, it does not copy it");
        assert!(plan.exe.is_file());
        assert!(plan.is_fresh().unwrap(), "the fingerprint describes the executable it was written with");
        let recorded = std::fs::read_to_string(plan.fingerprint_path()).unwrap();
        assert_eq!(recorded, format!("compiler x\nartifact {}\n", carrot_sha256::hex(b"program bytes")));
    }

    #[test]
    fn windows_virus_errors_stop_cache_fallback() {
        for code in [225, 226] {
            let error = std::io::Error::from_raw_os_error(code);
            assert_eq!(cache_result::<()>(Err(error)).is_err(), cfg!(windows));
        }
        for code in [2, 5, 32] {
            assert!(cache_result::<()>(Err(std::io::Error::from_raw_os_error(code))).unwrap().is_none());
        }
        assert_eq!(cache_result(Ok(42)).unwrap(), Some(42));
    }

    #[test]
    fn a_changed_executable_or_fingerprint_is_not_fresh() {
        let scratch = Scratch::new("fresh");
        let plan = Plan::new(scratch.0.join("bin"), "app", "compiler x\n".to_string());
        let staged = plan.staging().unwrap();
        std::fs::write(&staged, b"program bytes").unwrap();
        plan.publish(&staged).unwrap();

        std::fs::write(&plan.exe, b"truncated").unwrap();
        assert!(!plan.is_fresh().unwrap(), "an executable whose hash changed must be built again");
        std::fs::write(&plan.exe, b"program bytes").unwrap();
        assert!(plan.is_fresh().unwrap(), "restoring the bytes restores the hit");

        let other_inputs = Plan::new(scratch.0.join("bin"), "app", "compiler y\n".to_string());
        assert!(!other_inputs.is_fresh().unwrap(), "a different body is a different build");

        std::fs::remove_file(plan.fingerprint_path()).unwrap();
        assert!(!plan.is_fresh().unwrap(), "an executable without its fingerprint is not trusted");
    }

    #[test]
    fn a_failed_move_publishes_nothing() {
        let scratch = Scratch::new("failed-move");
        let plan = Plan::new(scratch.0.join("bin"), "app", "compiler x\n".to_string());
        assert!(plan.publish(&scratch.0.join("never-staged")).is_err());
        assert!(!plan.fingerprint_path().exists(), "no fingerprint is written for a program that was not moved");
        assert!(!plan.is_fresh().unwrap());
    }
}

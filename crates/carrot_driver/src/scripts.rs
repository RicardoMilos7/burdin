//! Script mode for `carrot run` (`spec/scripts.md`, SC4-SC7): a one-file target whose first line is a shebang or
//! whose leading doc block declares dependencies runs from a content-addressed cache, so the second run of an
//! unchanged script starts instantly. The cache lives under the Carrot home; a cache that cannot be written is
//! skipped, never fatal.

use crate::{Args, CompileOptions, TempDir, compile_bin_with_policy};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The binary's name inside one cache entry. It does not depend on the script's name, so the key alone decides
/// where a script's build lives.
const BINARY: &str = "script";

/// The file name of a script's binary: `script` plus the platform's executable suffix (`.exe` on Windows, nothing
/// elsewhere). `EXE_EXTENSION` has no dot, so it cannot be appended to a name directly.
fn binary_name() -> String {
    let suffix = crate::platform::exe_extension();
    if suffix.is_empty() { BINARY.to_string() } else { format!("{BINARY}.{suffix}") }
}

/// Runs a one-file target from a content-addressed cache when eligible (`spec/scripts.md`, SC5; `spec/target.md`,
/// TG2; issue #1122). Scripts (shebang or inline manifest) live under `cache/scripts/`; plain one-file targets live
/// under `cache/files/`. Returns `None` when the target is not a file or has flags that bypass caching (`-v`, `-g`,
/// `--emit`, `--const-steps`, `--target`).
pub(crate) fn run_script(args: &Args, options: &CompileOptions) -> Option<ExitCode> {
    let target = &args.target;
    if !target.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(target).ok()?;
    if is_script(&text) {
        return Some(run_cached(target, &text, args, options, "scripts"));
    }
    // Plain one-file target: cache under `cache/files/` when no flag needs a fresh front end or extra output.
    if options.verbose
        || options.debug
        || options.profile.debug
        || options.emit.is_some()
        || options.emit_ir.is_some()
        || options.emit_deps.is_some()
        || options.pgo_use.is_some()
        || options.const_steps.is_some()
        || carrot_tir::target::is_cross()
        || options.diagnostics.format != carrot_diag::DiagnosticFormat::Human
    {
        return None;
    }
    Some(run_cached(target, &text, args, options, "files"))
}

/// Whether a one-file target is a script: its first line is `#!`, or its leading doc block declares dependencies
/// (SC3).
pub(crate) fn is_script(text: &str) -> bool {
    text.starts_with("#!") || matches!(carrot_query::package::script_manifest(text), Ok(Some(_)))
}

fn run_cached(target: &Path, text: &str, args: &Args, options: &CompileOptions, bucket: &str) -> ExitCode {
    let automatic_cranelift = bucket == "files" && crate::dev_backend::automatic_requested(args, options);
    let key = match content_key(target, text, options, automatic_cranelift) {
        Ok(key) => key,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(1);
        }
    };
    let Some(cache) = carrot_query::package::home_dir().map(|home| home.join("cache").join(bucket).join(&key)) else {
        return build_uncached(target, args, options, automatic_cranelift);
    };
    let exe = cache.join(binary_name());
    if executable_ready(&exe) {
        return run_exe(&exe, args);
    }
    // Build into a staging directory and publish it with one rename, so a crash mid-build never leaves a
    // half-written binary where a later run would trust it.
    let staging = cache.with_extension(format!("tmp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    if let Err(e) = std::fs::create_dir_all(&staging) {
        // An unwritable home is not a broken script: fall back to a build that is not cached.
        let _ = e;
        return build_uncached(target, args, options, automatic_cranelift);
    }
    let staged_exe = staging.join(binary_name());
    let code = build_and_run(target, &staging, &staged_exe, args, options, automatic_cranelift);
    // The linker writes the binary only when the build succeeded; the program's own exit status is its own.
    if executable_ready(&staged_exe) {
        if let Some(parent) = cache.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::remove_dir_all(&cache);
        if std::fs::rename(&staging, &cache).is_err() {
            let _ = std::fs::remove_dir_all(&staging);
        }
    } else {
        let _ = std::fs::remove_dir_all(&staging);
    }
    code
}

fn executable_ready(exe: &Path) -> bool {
    exe.is_file() && (!crate::platform::browser() || crate::browser_wasm::sidecar(exe).is_file())
}

/// Builds without a cache, for a Carrot home that cannot hold one.
fn build_uncached(target: &Path, args: &Args, options: &CompileOptions, automatic_cranelift: bool) -> ExitCode {
    match TempDir::new() {
        Ok(dir) => {
            let exe = dir.path.join(binary_name());
            build_and_run(target, &dir.path, &exe, args, options, automatic_cranelift)
        }
        Err(e) => {
            eprintln!("error: cannot create a temporary directory: {e}");
            ExitCode::from(1)
        }
    }
}

/// The script's content key (SC5): its text, every package of its dependency closure (manifests and sources),
/// the compiler's identity, and the flags that change what a build produces.
fn content_key(
    target: &Path,
    text: &str,
    options: &CompileOptions,
    automatic_cranelift: bool,
) -> Result<String, String> {
    let mut hasher = DefaultHasher::new();
    "carrot-script-v1".hash(&mut hasher);
    // Keep existing pure-LLVM keys and never reuse a selected-or-fallback artifact for explicit LLVM.
    if automatic_cranelift {
        "automatic-cranelift-v1".hash(&mut hasher);
    }
    if crate::platform::webassembly() {
        carrot_tir::target::current().triple().hash(&mut hasher);
    }
    env!("CARROT_VERSION").hash(&mut hasher);
    env!("CARROT_GIT_COMMIT").hash(&mut hasher);
    carrot_codegen::llvm_version().hash(&mut hasher);
    text.hash(&mut hasher);
    // The file stem is the module name in `Type.path` (`spec/reflection.md`, RFL2), so two files with the same
    // text under different names compile to different binaries.
    target.file_stem().and_then(|s| s.to_str()).unwrap_or_default().hash(&mut hasher);
    options.profile.key().hash(&mut hasher);
    options.debug.hash(&mut hasher);
    options.strip.hash(&mut hasher);
    options.lto.hash(&mut hasher);
    options.pgo_generate.hash(&mut hasher);
    options.pgo_use.hash(&mut hasher);
    options.link_libs.hash(&mut hasher);
    // The dependency closure: the manifests and every source file of every package the load pulled in. The
    // embedded standard library has no directory, and the compiler's identity above covers it.
    let workspace = carrot_query::package::load(target)?;
    for package in &workspace.packages {
        let Some(dir) = &package.dir else { continue };
        package.name.hash(&mut hasher);
        hash_tree(dir, dir, &mut hasher)?;
    }
    // A second, independently seeded hash widens the key to 128 bits, like the query library's text fingerprints.
    let a = hasher.finish();
    let mut second = DefaultHasher::new();
    0x6a09_e667_f3bc_c909u64.hash(&mut second);
    (a, text).hash(&mut second);
    Ok(format!("{a:016x}{:016x}", second.finish()))
}

/// Hashes every file under `dir` with its path relative to `root`, in sorted order so the key is deterministic.
fn hash_tree(root: &Path, dir: &Path, hasher: &mut DefaultHasher) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            hash_tree(root, &path, hasher)?;
            continue;
        }
        let relative = path.strip_prefix(root).unwrap_or(&path).display().to_string();
        relative.hash(hasher);
        let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        bytes.hash(hasher);
    }
    Ok(())
}

/// Builds `target` to `exe` and runs it, passing its exit status through.
fn build_and_run(
    target: &Path,
    dir: &Path,
    exe: &Path,
    args: &Args,
    options: &CompileOptions,
    automatic_cranelift: bool,
) -> ExitCode {
    match compile_bin_with_policy(target, dir, Some(exe), options, None, automatic_cranelift) {
        Ok(_) => run_exe(exe, args),
        Err(code) => code,
    }
}

fn run_exe(exe: &Path, args: &Args) -> ExitCode {
    let mut command = match crate::program_command(exe) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };
    match command.args(&args.program_args).status() {
        Ok(status) => ExitCode::from(crate::exit_code_of(status)),
        Err(e) => {
            eprintln!("error: cannot run {}: {e}", exe.display());
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_binary_name_carries_the_platform_suffix() {
        let name = binary_name();
        assert!(name.starts_with(BINARY));
        // On Windows this is `script.exe`, never `scriptexe`: the linker and `CreateProcess` both add `.exe` to a
        // name that lacks it, so a wrong name builds and runs but is never found afterwards.
        assert_eq!(
            Path::new(&name).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default(),
            std::env::consts::EXE_EXTENSION
        );
    }

    #[test]
    fn scripts_are_told_apart_from_plain_files() {
        assert!(is_script("#!/usr/bin/env carrot run\nfn main() {}\n"));
        assert!(is_script("//! [dependencies]\n//! lib = { path = \"../lib\" }\nfn main() {}\n"));
        assert!(!is_script("fn main() {}\n"));
        assert!(!is_script("//! Just documentation.\nfn main() {}\n"));
        assert!(!is_script("\n#!/usr/bin/env carrot run\nfn main() {}\n"), "the shebang is the first line only");
    }
}

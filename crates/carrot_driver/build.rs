//! Build metadata for `carrot --version`: the version, the release channel, the target triple, the profile, and the
//! git commit the binary was built from.
//!
//! `CARROT_COMMIT` overrides the commit (useful in CI archives without a `.git` directory). `CARROT_VERSION` overrides
//! the version the workspace manifest declares (nightly builds append a prerelease suffix). `CARROT_CHANNEL` names the
//! channel (`dev`, `nightly`, or `stable`); local builds default to `dev`.
//!
//! `CARROT_STATIC_LLVM=1` also links the LLVM static archives into `carrot` (release builds do; docs/releasing.md).
//! They are passed as link arguments of the binary, so they come after every crate on the link line, where `inkwell`
//! and `llvm-sys` can find them. `crates/carrot_codegen/build.rs` links nothing in that mode. The helpers, and the
//! `std::path` and `std::process::Command` imports, come from `llvm_link.rs`.

include!("../carrot_codegen/llvm_link.rs");

fn main() {
    link_static_llvm();
    native_packages();
    for name in ["CARROT_COMMIT", "CARROT_VERSION", "CARROT_CHANNEL"] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    let target = std::env::var("TARGET").unwrap_or_else(|_| "unknown".to_string());
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".to_string());
    println!("cargo:rustc-env=CARROT_TARGET={target}");
    println!("cargo:rustc-env=CARROT_PROFILE={profile}");
    let commit = std::env::var("CARROT_COMMIT").ok().filter(|c| !c.is_empty()).unwrap_or_else(git_commit);
    println!("cargo:rustc-env=CARROT_GIT_COMMIT={commit}");
    let version = env_value("CARROT_VERSION")
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION"));
    if !valid_version(&version) {
        panic!(
            "CARROT_VERSION=`{version}` is not a MAJOR.MINOR.PATCH version (a -prerelease or +build suffix is allowed)"
        );
    }
    let channel = env_value("CARROT_CHANNEL").unwrap_or_else(|| "dev".to_string());
    if !matches!(channel.as_str(), "dev" | "nightly" | "stable") {
        panic!("CARROT_CHANNEL=`{channel}` is not dev, nightly, or stable");
    }
    println!("cargo:rustc-env=CARROT_VERSION={version}");
    println!("cargo:rustc-env=CARROT_CHANNEL={channel}");
}

/// A non-empty environment variable, or `None` when it is unset or empty.
fn env_value(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// `MAJOR.MINOR.PATCH`, optionally followed by a SemVer prerelease or build suffix. The value is embedded in the
/// binary and compared against release tags, so a typo must fail the build instead of shipping.
fn valid_version(version: &str) -> bool {
    let core = version.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    let numeric =
        parts.len() == 3 && parts.iter().all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    numeric
        && !version.ends_with(['.', '-', '+'])
        && version.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
}

/// The short hash of `HEAD`, or `unknown` outside a git checkout.
fn git_commit() -> String {
    let output = Command::new("git").args(["rev-parse", "--short=12", "HEAD"]).output();
    match output {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if text.is_empty() { "unknown".to_string() } else { text }
        }
        _ => "unknown".to_string(),
    }
}

/// The static LLVM link: the archives and system libraries as link arguments of the `carrot` binary.
fn link_static_llvm() {
    println!("cargo:rerun-if-env-changed=LLVM_SYS_231_PREFIX");
    println!("cargo:rerun-if-env-changed=CARROT_STATIC_LLVM");
    println!("cargo:rerun-if-changed=../carrot_codegen/llvm_link.rs");
    if !static_llvm_requested() {
        return;
    }
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    for argument in static_link_args(&llvm_prefix(), &target_os, &target_env) {
        println!("cargo:rustc-link-arg-bins={argument}");
    }
}

/// Only this compiler checkout supplies native code. A project, its dependencies and even CARROT_PACKAGES cannot
/// add C files or change the code embedded in the driver. Host links reuse one prebuilt object per package; cross
/// links need the same sources and local headers, since a host object cannot be used with a different target ABI.
fn native_packages() {
    use std::io::Write;

    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let mut registry = std::fs::File::create(out.join("native.rs")).unwrap();
    writeln!(registry, "&[").unwrap();
    let packages = [("audio", "audio"), ("gpu", "gpu"), ("fonts", "fonts"), ("radish", "ui"), ("window", "window")];
    for (name, stem) in packages {
        let dir = Path::new("../../packages").join(name).join("native");
        println!("cargo:rerun-if-changed={}", dir.display());
        if !dir.is_dir() {
            continue;
        }
        let source_name = format!("carrot_{stem}.c");
        let source = dir.join(&source_name);
        let mut build = cc::Build::new();
        build.file(&source).std("c11").opt_level(2).debug(false).static_crt(true);
        if build.get_compiler().is_like_msvc() {
            build.flag("/Brepro");
        }
        let object = build.compile_intermediates().pop().unwrap();
        writeln!(
            registry,
            "Native {{ name: {name:?}, source_name: {source_name:?}, object: include_bytes!({object:?}), sources: &["
        )
        .unwrap();
        let mut files = vec![source];
        for entry in dir.read_dir().unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "h") {
                files.push(path);
            }
        }
        files.sort();
        for path in files {
            let file = path.file_name().unwrap().to_str().unwrap();
            let absolute = path.canonicalize().unwrap();
            writeln!(registry, "({file:?}, include_bytes!({absolute:?})),").unwrap();
        }
        writeln!(registry, "]}},").unwrap();
    }
    writeln!(registry, "]").unwrap();
}

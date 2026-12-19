//! The platform the build is for (`spec/cross-compilation.md`): file names and link choices that follow `--target`
//! instead of the machine the compiler runs on. Without `--target` the answers are the host's, so a native build
//! behaves as it always has.

use carrot_tir::target::{self, Os, Target};

/// Whether the program is built for Windows.
pub(crate) fn windows() -> bool {
    target::current().os == Os::Windows
}

/// Whether the program is built for macOS.
pub(crate) fn macos() -> bool {
    target::current().os == Os::MacOs
}

/// Whether the program is built for Linux.
pub(crate) fn linux() -> bool {
    target::current().os == Os::Linux
}

/// Whether `--target` names a platform other than the host: the link then needs a cross toolchain.
pub(crate) fn is_cross() -> bool {
    target::is_cross()
}

/// Whether the program targets the WASI Preview 1 executable ABI.
pub(crate) fn wasi() -> bool {
    target::current().os == Os::Wasi
}

/// Whether the program targets the freestanding browser/worker ABI rather than WASI.
pub(crate) fn browser() -> bool {
    target::current().is_browser()
}

/// Whether the artifact is any WebAssembly module (including WASI).
pub(crate) fn webassembly() -> bool {
    target::current().is_wasm()
}

/// The extension of a target executable: `exe` for Windows, `wasm` for WebAssembly, none elsewhere.
pub(crate) fn exe_extension() -> &'static str {
    if windows() {
        "exe"
    } else if webassembly() {
        "wasm"
    } else {
        ""
    }
}

/// The name of the environment variable that names the cross linker (`CARROT_CC_<TRIPLE>`) or the sysroot
/// (`CARROT_SYSROOT_<TRIPLE>`) of the target being built for.
pub(crate) fn variable(prefix: &str) -> String {
    variable_for(target::current(), prefix)
}

/// `prefix` and the triple of `target` in upper case, every `-` an `_`.
fn variable_for(target: Target, prefix: &str) -> String {
    format!("{prefix}_{}", target.triple().to_ascii_uppercase().replace('-', "_"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variable_names_follow_the_triple() {
        let arm = Target::parse("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!(variable_for(arm, "CARROT_CC"), "CARROT_CC_AARCH64_UNKNOWN_LINUX_GNU");
        let windows = Target::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(variable_for(windows, "CARROT_SYSROOT"), "CARROT_SYSROOT_X86_64_PC_WINDOWS_MSVC");
    }
}

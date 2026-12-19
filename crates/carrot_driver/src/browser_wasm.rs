//! Freestanding browser WebAssembly linking and the portable Node command runner (spec/wasm-browser.md).
//! This path must not use a WASI CRT, sysroot, or ambient filesystem/environment imports.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::LinkOptions;

fn tool(variable: &str, names: &[&str]) -> Result<PathBuf, String> {
    let path = match std::env::var_os(variable).filter(|p| !p.is_empty()) {
        Some(configured) => {
            let path = PathBuf::from(&configured);
            if path.components().count() > 1 || path.is_absolute() {
                path
            } else {
                let name = configured.to_str().ok_or_else(|| format!("{variable} is not a valid executable name"))?;
                crate::linker::find_on_path(name).ok_or_else(|| format!("cannot find executable `{name}` on PATH"))?
            }
        }
        None => names
            .iter()
            .find_map(|name| crate::linker::find_on_path(name))
            .ok_or_else(|| format!("cannot find {} on PATH; set {variable} to its executable", names.join(" or ")))?,
    };
    if !path.is_file() {
        return Err(format!("cannot find executable `{}`", path.display()));
    }
    // wasm-ld is often a symlink to the generic lld driver. Preserve its file name so lld selects WebAssembly.
    std::path::absolute(&path).map_err(|error| format!("cannot resolve executable `{}`: {error}", path.display()))
}

/// Normal `foo.wasm` gets `foo.mjs`. For a custom extension, append `.mjs` so it cannot collide with the
/// binary or another custom output with the same base name.
pub(crate) fn sidecar(module: &Path) -> PathBuf {
    if module.extension().is_some_and(|extension| extension == "wasm") {
        module.with_extension("mjs")
    } else {
        let mut path = module.as_os_str().to_os_string();
        path.push(".mjs");
        path.into()
    }
}

fn command(node: &Path, module: &Path) -> Command {
    let mut command = Command::new(node);
    command.arg("--").arg(sidecar(module)).arg(module);
    command
}

/// The same ESM sidecar is used as browser/worker library and as the Node CLI for portable code.
pub(crate) fn program(module: &Path) -> Result<Command, String> {
    let node = tool("CARROT_BROWSER_NODE", &["node", "nodejs"])?;
    // Tests set a fresh process cwd after constructing their command. Neither path should become relative to it.
    let module = std::path::absolute(module)
        .map_err(|error| format!("cannot resolve module `{}`: {error}", module.display()))?;
    Ok(command(&node, &module))
}

fn link_arguments(objects: &[PathBuf], output: &Path, opts: &LinkOptions) -> Vec<OsString> {
    let mut args = [
        "--no-entry",
        "--export=carrot_start",
        "--export=carrot_alloc",
        "--export=carrot_free",
        "--export-memory",
        "--stack-first",
        "--fatal-warnings",
        "-o",
    ]
    .map(OsString::from)
    .to_vec();
    args.push(output.into());
    args.extend(objects.iter().map(OsString::from));
    if opts.strip {
        args.push("--strip-all".into());
    }
    args
}

pub(crate) fn link(objects: &[PathBuf], output: &Path, opts: &LinkOptions) -> Result<(), String> {
    let linker = tool("CARROT_WASM_LD", &["wasm-ld", "wasm-ld-23"])?;
    // Do not silence unresolved symbols. LLVM's explicit wasm import annotations admit only the intended hosts.
    let out = Command::new(&linker)
        .args(link_arguments(objects, output, opts))
        .output()
        .map_err(|error| format!("cannot run `{}`: {error}", linker.display()))?;
    if !out.status.success() {
        return Err(format!(
            "linking for wasm32-unknown-unknown failed ({}):\n{}{}",
            linker.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        ));
    }
    let loader = sidecar(output);
    std::fs::write(&loader, include_str!("templates/wasm_browser.mjs"))
        .map_err(|error| format!("cannot write browser loader `{}`: {error}", loader.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_names_preserve_custom_output_paths() {
        assert_eq!(sidecar(Path::new("out dir/app.wasm")), Path::new("out dir/app.mjs"));
        assert_eq!(sidecar(Path::new("out dir/app")), Path::new("out dir/app.mjs"));
        assert_eq!(sidecar(Path::new("out dir/app.webassembly")), Path::new("out dir/app.webassembly.mjs"));
        assert_ne!(sidecar(Path::new("out dir/app.mjs")), Path::new("out dir/app.mjs"));
    }

    #[test]
    fn node_never_interprets_the_module_path_as_a_flag() {
        let cmd = command(Path::new("node"), Path::new("/out dir/-app.wasm"));
        assert_eq!(cmd.get_args().collect::<Vec<_>>(), ["--", "/out dir/-app.mjs", "/out dir/-app.wasm"]);
    }

    #[test]
    fn freestanding_link_keeps_only_explicit_capabilities() {
        let opts = LinkOptions { strip: true, ..Default::default() };
        let args = link_arguments(&[PathBuf::from("a.o")], Path::new("app.wasm"), &opts);
        for expected in ["--no-entry", "--export-memory", "--export=carrot_start", "--fatal-warnings", "--strip-all"] {
            assert!(args.contains(&expected.into()), "{args:?}");
        }
        for arg in &args {
            let arg = arg.to_string_lossy();
            assert!(!arg.contains("sysroot") && !arg.contains("undefined") && !arg.contains("wasi"), "{args:?}");
        }
    }
}

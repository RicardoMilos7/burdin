//! Some official packages expose C interfaces to host APIs. Their C code belongs to the compiler distribution,
//! not to the project's build: build.rs compiles it once, tracks all its headers and embeds it in the driver.
//! The compiler fingerprint therefore invalidates cached programs when the shims change. Do not fetch code or
//! read a project's C files here, even when it declares a package with the same name.

use crate::platform;
use carrot_query::package;
use std::path::{Path, PathBuf};

struct Native {
    name: &'static str,
    source_name: &'static str,
    object: &'static [u8],
    sources: &'static [(&'static str, &'static [u8])],
}

const PACKAGES: &[Native] = include!(concat!(env!("OUT_DIR"), "/native.rs"));

/// Add each required object once, before the manifest's system libraries. A workspace contains canonical package
/// directories; an explicit path dependency shadowing an official name is not that package. The entry package
/// itself may be a copied official package (the source-test harness copies it to a temporary directory). A doc
/// test preserves that exception for its documented test target: `doc_test_entry` is the canonical directory
/// selected by the test runner, not the generated wrapper or an arbitrary named dependency.
pub(crate) fn append_objects(
    objects: &mut Vec<PathBuf>,
    loaded: &package::Workspace,
    dir: &Path,
    doc_test_entry: Option<&Path>,
) -> Result<(), String> {
    let is_used = |name: &str| {
        loaded.packages.iter().enumerate().any(|(i, p)| {
            p.name == name
                && (i == loaded.entry_package
                    || is_official(name, p.dir.as_deref())
                    || doc_test_entry.is_some_and(|entry| p.dir.as_deref() == Some(entry)))
        })
    };
    let radish_used = is_used("radish");
    for native in PACKAGES {
        // `radish`'s native shim (`carrot_ui.c`) delegates windowing to `window`'s shim (`carrot_window.c`).
        let used = is_used(native.name) || (native.name == "window" && radish_used);
        if !used {
            continue;
        }
        let stem = format!("carrot_{}", native.name);
        let object = dir.join(&stem).with_extension(if platform::windows() { "obj" } else { "o" });
        if platform::is_cross() {
            native.cross_compile(&dir.join(&stem), &object)?;
        } else {
            write(&object, native.object)?;
        }
        objects.push(object);
    }
    Ok(())
}

fn is_official(name: &str, dir: Option<&Path>) -> bool {
    let Some(dir) = dir else { return false };
    package::official_root().and_then(|root| root.canonicalize().ok()).is_some_and(|root| root.join(name) == dir)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|error| format!("cannot write `{}`: {error}", path.display()))
}

impl Native {
    /// Compile only the bundled sources, into the current link's temporary directory. The cross linker already
    /// requires this clang driver and target SDK. Checks and no-link builds stop before this step.
    fn cross_compile(&self, dir: &Path, object: &Path) -> Result<(), String> {
        let cc = crate::cross_compiler()?;
        std::fs::create_dir(dir).map_err(|error| format!("cannot create `{}`: {error}", dir.display()))?;
        for (file, bytes) in self.sources {
            write(&dir.join(file), bytes)?;
        }
        let source = dir.join(self.source_name);
        let mut command = std::process::Command::new(&cc);
        command.args(crate::cross_target_args(&cc, crate::cross_sysroot().as_deref()));
        if crate::is_msvc_style(&cc) {
            command.args(["/nologo", "/std:c11", "/O2", "/MT", "/Brepro", "/c"]);
            command.arg(format!("/Fo{}", object.display())).arg(format!("/Tc{}", source.display()));
        } else {
            if !platform::windows() {
                command.arg("-fPIC");
            }
            command.args(["-std=c11", "-O2", "-c"]).arg(source).arg("-o").arg(object);
        }
        let out = command.output().map_err(|e| crate::linker_error(&cc, e))?;
        if !out.status.success() {
            return Err(format!(
                "compiling the official `{}` shim for `{}` failed ({cc}):\n{}{}",
                self.name,
                carrot_tir::target::current().triple(),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(())
    }
}

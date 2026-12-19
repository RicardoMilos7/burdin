//! WASI Preview 1 executable linking and the host runner (spec/wasm.md).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::LinkOptions;

/// Select a single executable, not a shell command. A wrapper may add its own configuration.
fn runner() -> Result<PathBuf, String> {
    let path = match std::env::var_os("CARROT_WASI_RUNNER").filter(|p| !p.is_empty()) {
        Some(configured) => {
            let path = PathBuf::from(&configured);
            if path.components().count() > 1 || path.is_absolute() {
                path
            } else {
                let name = configured.to_str().ok_or("CARROT_WASI_RUNNER is not a valid executable name")?;
                crate::linker::find_on_path(name).ok_or_else(|| format!("cannot find runner `{name}` on PATH"))?
            }
        }
        None => crate::linker::find_on_path("wasmtime")
            .ok_or("no WASI runner found; install wasmtime or set CARROT_WASI_RUNNER to its executable")?,
    };
    path.canonicalize().map_err(|error| format!("cannot find WASI runner `{}`: {error}", path.display()))
}

/// Build the command before appending guest args. A separator *before* the absolute module path terminates
/// Wasmtime's option parsing; inserting it after the module would instead pass `--` to the guest.
fn command(
    executable: &Path,
    work: &Path,
    mounts: &[&Path],
    guest_env: &[(&OsStr, &OsStr)],
) -> Result<Command, String> {
    let mut command = Command::new(runner()?);
    // Resolve the relative preopen using `current_dir`, so a literal `::` in the host cwd
    // cannot accidentally be parsed as a HOST::GUEST remapping.
    command.args(["run", "--dir=."]);
    for mount in mounts {
        command.arg(mount_argument(mount)?);
    }
    for (name, value) in guest_env {
        // Put only the name in argv. Explicitly inherited values stay in the process environment.
        let mut arg = OsString::from("--env=");
        arg.push(name);
        command.arg(arg).env(name, value);
    }
    command.arg("--").arg(executable).current_dir(work);
    Ok(command)
}

fn mount_argument(mount: &Path) -> Result<OsString, String> {
    let path = mount.to_str().ok_or_else(|| format!("WASI cannot preopen a non-UTF-8 path: {}", mount.display()))?;
    if path.contains("::") {
        return Err(format!("WASI cannot preopen {}: `::` is reserved for Wasmtime path remapping", mount.display()));
    }
    Ok(format!("--dir={path}").into())
}

/// Run a normal program with an explicit current-directory preopen and only opted-in guest environment variables.
pub(crate) fn program(executable: &Path) -> Result<Command, String> {
    let work = std::env::current_dir().map_err(|error| format!("cannot determine the working directory: {error}"))?;
    let allow = match std::env::var("CARROT_WASI_ENV") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(std::env::VarError::NotUnicode(_)) => return Err("CARROT_WASI_ENV must be valid UTF-8".to_string()),
    };
    let mut vars = Vec::new();
    for name in allow.split(',').map(str::trim).filter(|name| !name.is_empty()) {
        if !environment_name(name) {
            return Err(format!("invalid environment variable name in CARROT_WASI_ENV: `{name}`"));
        }
        if let Some(value) = std::env::var_os(name) {
            vars.push((OsStr::new(name), value));
        }
    }
    let guest_env: Vec<_> = vars.iter().map(|(name, value)| (*name, value.as_os_str())).collect();
    command(executable, &work, &[], &guest_env)
}

fn environment_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Only the test's own directories and explicit test configuration are visible to the guest.
pub(crate) fn test(
    executable: &Path,
    work: &Path,
    mounts: &[&Path],
    cache: &Path,
    test_environment: &Command,
) -> Result<Command, String> {
    let guest_env: Vec<_> = test_environment
        .get_envs()
        .filter_map(|(name, value)| {
            // PATH and (on Windows) system environment variables exist only for the native loader.
            if matches!(
                name.to_str(),
                Some(
                    "PATH"
                        | "SystemRoot"
                        | "SystemDrive"
                        | "windir"
                        | "ComSpec"
                        | "PATHEXT"
                        | "NUMBER_OF_PROCESSORS"
                        | "PROCESSOR_ARCHITECTURE"
                        | "OS"
                )
            ) {
                None
            } else {
                value.map(|value| (name, value))
            }
        })
        .collect();
    let mut command = command(executable, work, mounts, &guest_env)?;
    command.env_clear();
    // Keep the host-only Wasmtime code cache writable even if HOME is read-only. Prefer a configured
    // external cache so repeated test processes can reuse the compiled module.
    command.env("XDG_CACHE_HOME", std::env::var_os("XDG_CACHE_HOME").unwrap_or_else(|| cache.into()));
    // Keep host loader setup (not guest data) available under test-runner isolation.
    for (key, value) in test_environment.get_envs() {
        if let Some(value) = value {
            command.env(key, value);
        }
    }
    Ok(command)
}

/// Make a command module using wasi-libc's `_start`, not the host's linker arguments or CRT.
pub(crate) fn link(objects: &[PathBuf], output: &Path, opts: &LinkOptions) -> Result<(), String> {
    let cc = crate::cross_compiler()?;
    if crate::is_msvc_style(&cc) {
        return Err(format!("cannot link WASI with `{cc}`; set CARROT_CC_WASM32_WASI to a WASI SDK clang driver"));
    }
    let sysroot = crate::cross_sysroot();
    let mut args = crate::cross_target_args(&cc, sysroot.as_deref());
    // On WASI libc supplies the math functions and there is no pthread, system loader, or export-dynamic link.
    args.extend(
        ["-fuse-ld=lld", "-mexec-model=command", "-Wl,--stack-first", "-Wl,--fatal-warnings", "-o"].map(OsString::from),
    );
    args.push(output.into());
    args.extend(objects.iter().map(OsString::from));
    if opts.lto {
        args.push("-flto".into());
    }
    if opts.debug {
        args.push("-g".into());
    }
    if opts.strip {
        args.push("-s".into());
    }
    let out = Command::new(&cc).args(&args).output().map_err(|error| crate::linker_error(&cc, error))?;
    if !out.status.success() {
        return Err(format!(
            "linking for `wasm32-wasi` failed ({cc}):\n{}{}\nnote: set CARROT_CC_WASM32_WASI and \
             CARROT_SYSROOT_WASM32_WASI to the clang driver and sysroot from a WASI SDK",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_mounts_cannot_reinterpret_literal_delimiters() {
        assert_eq!(mount_argument(Path::new("/spaces allowed")).unwrap(), "--dir=/spaces allowed");
        assert!(mount_argument(Path::new("/user::path")).unwrap_err().contains("reserved"));
    }

    #[test]
    fn environment_names_cannot_smuggle_runner_flags_or_values() {
        for name in ["_ARG", "a", "ALPHA_2"] {
            assert!(environment_name(name));
        }
        for name in ["", "2FOO", "A=secret", "--foo", "a b", "a,b", "café"] {
            assert!(!environment_name(name));
        }
    }
}

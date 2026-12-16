//! Choosing the linker (issues #335 and #1487): a fast linker when one is installed, `CARROT_LD` when it is set, and the
//! platform's own linker otherwise.
//!
//! On Linux and macOS the object files are linked through the system C compiler driver (`CARROT_CC` or `cc`), which
//! supplies the C runtime, the startup files, and the libraries, and adds 1 to 4 ms to a link. A fast linker takes the
//! linker's part of that job over through `-fuse-ld=<name>`: the driver still finds the C runtime, and the named linker
//! does the work. The choice is:
//!
//!   1. `CARROT_LD` when it is set: a linker name (`mold`, `wild`, `lld`, `gold`, ...), the path of the linker
//!      executable (clang accepts a path; gcc does not), or `platform`/`default` to force the compiler driver's own
//!      linker;
//!   2. otherwise, on Linux, the fastest one on `PATH`: `mold`, then `lld`, by the names both gcc and clang look for
//!      (`ld.mold`, `ld.lld`);
//!   3. otherwise the compiler driver's own linker.
//!
//! wild is only used when `CARROT_LD` names it: wild 0.11 rejects a version script with a `[` in a quoted name, which a
//! program with a function of an array type has. gcc has no `-fuse-ld` name for it and starts it as its `ld` (`-B`).
//!
//! macOS keeps its platform linker: ld64 is already the native, parallel linker. `--lto` also keeps the driver's
//! linker, because LLVM bitcode needs lld (not mold or wild) and the installed lld may not be the LLVM version that
//! produced the bitcode.
//!
//! On Windows the linker runs by itself, with no compiler driver: `cl` would only start `link.exe`. It is `lld-link` when
//! one is installed, on `PATH` or with Visual Studio, and `link.exe` otherwise. `CARROT_LD=lld` or the path of an
//! `lld-link` asks for the first, and `CARROT_LD=link` for the second. With `CARROT_CC` set, the link goes through that
//! compiler driver.
//!
//! A sanitizer or fuzz build keeps it as well, whatever else is installed: those runtimes start up from module
//! constructors (`asan.module_ctor`, libFuzzer's coverage registration), which LLVM emits into `.ctors` — the C API
//! cannot turn its `.init_array` option on — and lld keeps `.ctors` as a section of its own, where libc never runs
//! it. An lld-linked sanitizer binary would come up uninitialized, silently (`choose_for_runtime`).

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The linker a link command names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Linker {
    /// The C compiler driver's own linker: no `-fuse-ld`.
    Platform,
    /// `-fuse-ld=<value>`: a linker name (`lld`, `mold`) or, with clang, the path of the linker executable.
    Named(String),
}

impl Linker {
    /// The `-fuse-ld=` value, when a linker is named.
    pub(crate) fn fuse_ld(&self) -> Option<&str> {
        match self {
            Linker::Platform => None,
            Linker::Named(value) => Some(value),
        }
    }
}

/// Where the choice came from, so a failed link can say how to change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The compiler driver's own linker (the default, or `CARROT_LD=platform`).
    Platform,
    /// `CARROT_LD` named the linker.
    Environment,
    /// No `CARROT_LD`, and an installed fast linker was found.
    Automatic,
}

/// The linker and where it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Choice {
    pub(crate) linker: Linker,
    pub(crate) origin: Origin,
}

impl Choice {
    fn platform() -> Choice {
        Choice { linker: Linker::Platform, origin: Origin::Platform }
    }

    fn from_environment(linker: Linker) -> Choice {
        Choice { linker, origin: Origin::Environment }
    }

    fn automatic(linker: Linker) -> Choice {
        Choice { linker, origin: Origin::Automatic }
    }
}

/// `CARROT_LD` values that mean "let the compiler driver choose" on every platform.
fn is_platform_name(value: &str) -> bool {
    matches!(value.to_ascii_lowercase().as_str(), "platform" | "default")
}

/// The same, plus the names of the only linker an MSVC-style driver has.
fn is_msvc_platform_name(value: &str) -> bool {
    is_platform_name(value) || matches!(value.to_ascii_lowercase().as_str(), "link" | "link.exe" | "msvc")
}

/// Whether a linker is wild, by name or by path.
fn is_wild(value: &str) -> bool {
    matches!(program_name(value), "wild" | "ld.wild")
}

/// The directory that makes a compiler driver start wild: one whose `ld` is it, for `-B`. Only clang knows wild by name.
/// Dropping it removes it.
pub(crate) struct WildDir(PathBuf);

impl WildDir {
    /// The directory for `choice`, when that is wild.
    pub(crate) fn of(choice: &Choice) -> Result<Option<WildDir>, String> {
        let Some(value) = choice.linker.fuse_ld().filter(|value| is_wild(value)) else { return Ok(None) };
        let program = if value.contains('/') {
            PathBuf::from(value)
        } else {
            find_on_path(value)
                .ok_or_else(|| format!("linking failed: there is no `{value}` on PATH{}", failure_note(choice)))?
        };
        static SERIAL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = WildDir(std::env::temp_dir().join(format!("carrot-ld-{}-{serial}", std::process::id())));
        let _ = std::fs::remove_dir_all(&dir.0);
        let made = std::fs::create_dir_all(&dir.0).and_then(|()| link_file(&program, &dir.0.join("ld")));
        made.map_err(|e| format!("cannot make {}: {e}", dir.0.display()))?;
        Ok(Some(dir))
    }

    /// The compiler driver's argument.
    pub(crate) fn argument(&self) -> OsString {
        let mut argument = OsString::from("-B");
        argument.push(&self.0);
        argument
    }
}

impl Drop for WildDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn link_file(program: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(program, link)
}

/// wild links ELF files, and no Windows build asks for it.
#[cfg(not(unix))]
fn link_file(program: &Path, link: &Path) -> std::io::Result<()> {
    std::fs::copy(program, link).map(|_| ())
}

/// The name of the program a `CARROT_LD` value names, without its directory and `.exe`.
fn program_name(value: &str) -> &str {
    let name = value.rsplit(['/', '\\']).next().unwrap_or(value);
    name.strip_suffix(".exe").unwrap_or(name)
}

/// Whether a `CARROT_LD` value names mold, by name or by path.
fn is_mold(value: &str) -> bool {
    program_name(value).eq_ignore_ascii_case("mold")
}

/// The `lld-link` a Windows link runs by itself: the one `CARROT_LD` named, or else the one on `PATH` or `bundled` with
/// Visual Studio. `None` is `link.exe`.
pub(crate) fn lld_link(
    choice: &Choice,
    asked: bool,
    find: impl Fn(&str) -> Option<PathBuf>,
    bundled: impl FnOnce() -> Option<PathBuf>,
) -> Result<Option<(PathBuf, Choice)>, String> {
    let program = match &choice.linker {
        Linker::Named(value) if value.contains(['/', '\\']) => return Ok(Some((value.into(), choice.clone()))),
        Linker::Named(_) => find("lld-link").or_else(bundled).ok_or(
            "CARROT_LD selects lld, and there is no `lld-link` on PATH or in the Visual Studio installation; install \
             LLVM, set CARROT_LD to the path of `lld-link`, or unset it",
        )?,
        // `CARROT_LD` asked for `link.exe`.
        Linker::Platform if asked => return Ok(None),
        Linker::Platform => match find("lld-link").or_else(bundled) {
            Some(program) => {
                return Ok(Some((program, Choice::automatic(Linker::Named("lld-link".to_string())))));
            }
            None => return Ok(None),
        },
    };
    Ok(Some((program, choice.clone())))
}

/// Chooses the linker.
///
/// `msvc_style` is the compiler driver's command-line family; `lto` is `--lto`; `automatic` says whether a fast
/// linker may be picked without being asked for (it is, on Linux); `environment` is `CARROT_LD`; `find` locates a
/// program on `PATH`.
pub(crate) fn choose(
    msvc_style: bool,
    lto: bool,
    automatic: bool,
    environment: Option<&str>,
    find: impl Fn(&str) -> Option<PathBuf>,
) -> Result<Choice, String> {
    let environment = environment.map(str::trim).filter(|value| !value.is_empty());
    if msvc_style {
        return match environment {
            None => Ok(Choice::platform()),
            Some(value) if is_msvc_platform_name(value) => Ok(Choice::platform()),
            // `lld` is the name every other platform has for it.
            Some(value) if value.eq_ignore_ascii_case("lld") => {
                Ok(Choice::from_environment(Linker::Named("lld-link".to_string())))
            }
            Some(value) if program_name(value).eq_ignore_ascii_case("lld-link") => {
                Ok(Choice::from_environment(Linker::Named(value.to_string())))
            }
            Some(value) => Err(format!(
                "CARROT_LD=`{value}` is not supported here: a Windows build links with `lld-link` or `link.exe`; set \
                 CARROT_LD to `lld`, the path of an `lld-link`, or `link`, or unset it"
            )),
        };
    }
    if let Some(value) = environment {
        if is_platform_name(value) {
            return Ok(Choice::platform());
        }
        if lto && (is_mold(value) || is_wild(value)) {
            return Err(format!(
                "`--lto` links LLVM bitcode, which {} cannot read; use `CARROT_LD=lld` or unset CARROT_LD",
                program_name(value)
            ));
        }
        return Ok(Choice::from_environment(Linker::Named(value.to_string())));
    }
    if !automatic || lto {
        return Ok(Choice::platform());
    }
    // The names, not paths: gcc and clang turn `-fuse-ld=<name>` into `ld.<name>` on `PATH`, and that is what the
    // packages install (mold ships `ld.mold`; lld's `lld` package ships `ld.lld`).
    for (name, driver) in [("mold", "ld.mold"), ("lld", "ld.lld")] {
        if find(driver).is_some() {
            return Ok(Choice::automatic(Linker::Named(name.to_string())));
        }
    }
    Ok(Choice::platform())
}

/// Chooses the linker of a sanitizer or fuzz build: always the compiler driver's own.
///
/// LLVM's module constructors — AddressSanitizer's global registration, libFuzzer's coverage registration — are
/// emitted into `.ctors`, which the GNU linker's default script folds into `.init_array` and lld does not: lld keeps
/// a `.ctors` section that libc never runs, so the runtime would start uninitialized and fail silently. `CARROT_LD`
/// names the linker everywhere else, so naming one here is a usage error rather than a setting quietly ignored.
pub(crate) fn choose_for_runtime(environment: Option<&str>) -> Result<Choice, String> {
    let environment = environment.map(str::trim).filter(|value| !value.is_empty());
    match environment {
        Some(value) if !is_platform_name(value) => Err(format!(
            "CARROT_LD=`{value}` does not apply to a sanitizer or fuzz build: their runtimes start up from module \
             constructors in `.ctors`, which lld leaves in a section libc never runs; unset CARROT_LD, or set \
             CARROT_LD=platform"
        )),
        _ => Ok(Choice::platform()),
    }
}

/// The note a failed link adds when something other than the platform linker was chosen, or empty text.
pub(crate) fn failure_note(choice: &Choice) -> String {
    match (choice.origin, choice.linker.fuse_ld()) {
        (Origin::Environment, Some(value)) => format!(
            "\nnote: CARROT_LD selected the `{value}` linker; unset CARROT_LD to use the compiler's default linker"
        ),
        (Origin::Automatic, Some("lld-link")) => "\nnote: the `lld-link` linker was selected automatically because it \
             is installed; set CARROT_LD=link to use `link.exe`"
            .to_string(),
        (Origin::Automatic, Some(value)) => format!(
            "\nnote: the `{value}` linker was selected automatically because it is on PATH; \
             set CARROT_LD=platform to use the compiler's default linker"
        ),
        _ => String::new(),
    }
}

/// Finds `name` on `PATH`. On Windows an executable's `.exe` is implied, as `Command::new` implies it.
pub(crate) fn find_on_path(name: &str) -> Option<PathBuf> {
    find_in_path(std::env::var_os("PATH"), name)
}

fn find_in_path(path: Option<OsString>, name: &str) -> Option<PathBuf> {
    for dir in std::env::split_paths(&path?) {
        let candidate = dir.join(name);
        if is_program(&candidate) {
            return Some(candidate);
        }
        if !std::env::consts::EXE_EXTENSION.is_empty() {
            // Appended, not `with_extension`: a name like `ld.lld` must not become `ld.exe`.
            let with_extension = dir.join(format!("{name}.{}", std::env::consts::EXE_EXTENSION));
            if is_program(&with_extension) {
                return Some(with_extension);
            }
        }
    }
    None
}

/// Whether `path` is a program: a regular file that carries an execute bit.
#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata().is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// Whether `path` is a program: on Windows a regular file is enough, since the extension is what makes it run.
#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.metadata().is_ok_and(|metadata| metadata.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(names: &'static [&'static str]) -> impl Fn(&str) -> Option<PathBuf> {
        move |name| names.contains(&name).then(|| PathBuf::from(format!("/usr/bin/{name}")))
    }

    fn choose_auto(names: &'static [&'static str]) -> Choice {
        choose(false, false, true, None, found(names)).unwrap()
    }

    #[test]
    fn without_carrot_ld_mold_is_preferred_then_lld_and_never_wild() {
        assert_eq!(choose_auto(&["ld.mold", "wild", "ld.lld"]).linker, Linker::Named("mold".into()));
        assert_eq!(choose_auto(&["wild"]).linker, Linker::Platform);
        assert_eq!(choose_auto(&["ld.lld"]).linker, Linker::Named("lld".into()));
        assert_eq!(choose_auto(&[]).linker, Linker::Platform);
        assert_eq!(choose_auto(&["ld.mold"]).origin, Origin::Automatic);
    }

    #[test]
    fn an_existing_linker_is_not_picked_without_automatic_selection() {
        let choice = choose(false, false, false, None, found(&["ld.mold", "ld.lld"])).unwrap();
        assert_eq!(choice.linker, Linker::Platform);
        // macOS and Windows keep the platform linker; `CARROT_LD` can still name one.
        let forced = choose(false, false, false, Some("lld"), found(&[])).unwrap();
        assert_eq!(forced.linker, Linker::Named("lld".into()));
        assert_eq!(forced.origin, Origin::Environment);
    }

    #[test]
    fn carrot_ld_wins_over_the_automatic_choice() {
        let choice = choose(false, false, true, Some("lld"), found(&["ld.mold", "ld.lld"])).unwrap();
        assert_eq!(choice.linker, Linker::Named("lld".into()));
        assert_eq!(choice.origin, Origin::Environment);
    }

    #[test]
    fn platform_names_force_the_compiler_drivers_linker() {
        for value in ["platform", "default", "PLATFORM"] {
            let choice = choose(false, false, true, Some(value), found(&["ld.mold"])).unwrap();
            assert_eq!(choice.linker, Linker::Platform, "{value}");
            assert_eq!(choice.origin, Origin::Platform, "{value}");
        }
        // An empty value is the same as unset: the automatic choice still applies.
        assert_eq!(
            choose(false, false, true, Some("  "), found(&["ld.lld"])).unwrap().linker,
            Linker::Named("lld".into())
        );
    }

    #[test]
    fn lto_keeps_the_drivers_linker_and_refuses_mold() {
        assert_eq!(choose(false, true, true, None, found(&["ld.mold", "ld.lld"])).unwrap().linker, Linker::Platform);
        let error = choose(false, true, true, Some("mold"), found(&[])).unwrap_err();
        assert!(error.contains("`--lto`") && error.contains("mold"), "{error}");
        let error = choose(false, true, true, Some("/opt/wild"), found(&[])).unwrap_err();
        assert!(error.contains("`--lto`") && error.contains("wild"), "{error}");
        // lld does link LLVM bitcode, so asking for it is allowed.
        assert_eq!(choose(false, true, true, Some("lld"), found(&[])).unwrap().linker, Linker::Named("lld".into()));
    }

    #[test]
    fn a_path_to_mold_is_recognized_for_lto() {
        let error = choose(false, true, false, Some("/usr/bin/mold"), found(&[])).unwrap_err();
        assert!(error.contains("mold"), "{error}");
        let choice = choose(false, false, false, Some("/opt/mold/bin/mold"), found(&[])).unwrap();
        assert_eq!(choice.linker, Linker::Named("/opt/mold/bin/mold".into()));
    }

    #[test]
    fn an_msvc_style_driver_has_link_exe_and_lld_link() {
        assert_eq!(choose(true, false, true, None, found(&["ld.lld"])).unwrap().linker, Linker::Platform);
        for value in ["platform", "link", "LINK.EXE", "msvc"] {
            assert_eq!(choose(true, false, true, Some(value), found(&[])).unwrap().linker, Linker::Platform, "{value}");
        }
        for (value, named) in
            [("lld", "lld-link"), ("lld-link", "lld-link"), (r"C:\llvm\lld-link.exe", r"C:\llvm\lld-link.exe")]
        {
            let choice = choose(true, false, true, Some(value), found(&[])).unwrap();
            assert_eq!(choice, Choice::from_environment(Linker::Named(named.into())), "{value}");
        }
        for value in ["mold", "/usr/bin/ld.lld"] {
            let error = choose(true, false, true, Some(value), found(&[])).unwrap_err();
            assert!(error.contains("CARROT_LD") && error.contains(value), "{value}: {error}");
            assert!(error.contains("link.exe"), "{value}: {error}");
        }
    }

    #[test]
    fn lld_link_is_found_on_the_path_then_in_visual_studio_then_not_at_all() {
        let bundled = || Some(PathBuf::from("vs/lld-link.exe"));
        let pick = |environment: Option<&str>, names, bundled: Option<PathBuf>| {
            let choice = choose(true, false, true, environment, found(&[])).unwrap();
            lld_link(&choice, environment.is_some(), found(names), || bundled)
        };
        let (program, choice) = pick(None, &["lld-link"], bundled()).unwrap().unwrap();
        assert_eq!((program, choice.origin), (PathBuf::from("/usr/bin/lld-link"), Origin::Automatic));
        assert!(failure_note(&choice).contains("CARROT_LD=link"), "{}", failure_note(&choice));
        assert_eq!(pick(None, &[], bundled()).unwrap().unwrap().0, bundled().unwrap());
        assert_eq!(pick(None, &[], None).unwrap(), None);
        assert_eq!(pick(Some("link"), &["lld-link"], bundled()).unwrap(), None);
        let (program, choice) = pick(Some("lld"), &[], bundled()).unwrap().unwrap();
        assert_eq!((program, choice.origin), (bundled().unwrap(), Origin::Environment));
        assert_eq!(pick(Some("D:/lld-link.exe"), &[], None).unwrap().unwrap().0, PathBuf::from("D:/lld-link.exe"));
        assert!(pick(Some("lld"), &[], None).unwrap_err().contains("no `lld-link`"));
    }

    #[test]
    fn a_sanitizer_or_fuzz_build_keeps_the_drivers_linker() {
        assert_eq!(choose_for_runtime(None).unwrap().linker, Linker::Platform);
        assert_eq!(choose_for_runtime(Some("platform")).unwrap().linker, Linker::Platform);
        assert_eq!(choose_for_runtime(Some(" ")).unwrap().linker, Linker::Platform);
        // Naming a fast linker there is a usage error, not a setting that is quietly ignored: the runtime's module
        // constructors would not run under lld.
        let error = choose_for_runtime(Some("lld")).unwrap_err();
        assert!(error.contains("CARROT_LD") && error.contains("lld"), "{error}");
        assert!(error.contains(".ctors") && error.contains("sanitizer"), "{error}");
    }

    #[test]
    fn a_failed_link_says_how_to_change_the_choice() {
        let note = failure_note(&choose(false, false, true, Some("gold"), found(&[])).unwrap());
        assert!(note.contains("CARROT_LD") && note.contains("gold"), "{note}");
        let note = failure_note(&choose_auto(&["ld.mold"]));
        assert!(note.contains("automatic") && note.contains("CARROT_LD=platform"), "{note}");
        let note = failure_note(&choose(false, false, true, None, found(&[])).unwrap());
        assert!(note.is_empty(), "{note}");
    }

    #[test]
    fn wild_is_the_ld_of_a_directory_that_goes_away() {
        assert!(WildDir::of(&choose_auto(&["ld.mold"])).unwrap().is_none());
        let here = std::env::current_exe().unwrap();
        let wild = here.with_file_name("wild");
        let choice = Choice::from_environment(Linker::Named(wild.to_string_lossy().replace('\\', "/")));
        std::fs::write(&wild, "").unwrap();
        let dir = WildDir::of(&choice).unwrap().expect("a directory");
        let path = PathBuf::from(dir.argument().to_string_lossy().strip_prefix("-B").unwrap());
        assert!(path.join("ld").is_file());
        drop(dir);
        assert!(!path.exists());
        std::fs::remove_file(&wild).unwrap();
        let missing = Choice::from_environment(Linker::Named("wild".into()));
        if find_on_path("wild").is_none() {
            assert!(WildDir::of(&missing).err().unwrap().contains("CARROT_LD selected the `wild` linker"));
        }
    }

    #[test]
    fn a_linker_driver_name_is_found_on_the_path() {
        let dir =
            std::env::temp_dir().join(format!("carrot-path-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // On Windows the extension is appended, so a dotted name keeps its own dot (`ld.lld.exe`).
        let name = if std::env::consts::EXE_EXTENSION.is_empty() {
            "ld.probe".to_string()
        } else {
            format!("ld.probe.{}", std::env::consts::EXE_EXTENSION)
        };
        let program = dir.join(&name);
        std::fs::write(&program, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = Some(dir.clone().into_os_string());
        assert_eq!(find_in_path(path.clone(), "ld.probe"), Some(program.clone()));
        assert_eq!(find_in_path(path, "ld.missing"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

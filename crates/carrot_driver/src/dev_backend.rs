//! Explicit, cache-isolated experimental development backends.

use crate::{Args, CompileOptions, cli};
#[cfg(feature = "cranelift")]
use std::process::Command;
use std::process::ExitCode;

pub(crate) const JIT_CHILD: &str = "__carrot_cranelift_jit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backend {
    Llvm,
    Cranelift,
}

impl Backend {
    pub(crate) fn parse(name: &str) -> Result<Self, String> {
        match name {
            "llvm" => Ok(Self::Llvm),
            "cranelift" => Ok(Self::Cranelift),
            _ => Err(format!("unknown codegen backend `{name}`: expected llvm or cranelift")),
        }
    }
}

/// Whether the caller may try default AOT selection. Keep the scripts and their existing cache on LLVM;
/// the file cache mixes the policy into its content key before knowing whether this program qualifies.
pub(crate) fn automatic_requested(args: &Args, options: &CompileOptions) -> bool {
    cfg!(all(feature = "cranelift", target_os = "linux", target_arch = "x86_64"))
        && matches!(args.command.as_str(), "build" | "run")
        && args.backend.is_none()
        && !args.jit
        && !args.release
        && options.profile.name == "dev"
        && !options.profile.opt_level.optimized()
        && options.profile.packages.is_empty()
        && args.target.extension().is_some_and(|extension| extension == "ct")
        && args.target.is_file()
        && matches!(args.scope, crate::workspace::Scope::Standalone)
        && args.bin_target.is_none()
        && !args.bins
        && !args.lib_only
        && !args.tests
        && !args.all_targets
        && args.example.is_none()
        && !args.examples
        && args.cross.is_none()
        && !options.debug
        && !options.profile.debug
        && !options.profile_alloc
        && !options.profile_cpu
        && !options.strip
        && !options.lto
        && !options.pgo_generate
        && options.pgo_use.is_none()
        && !options.sanitize.instruments()
        && !options.sanitize.needs_runtime()
        && options.emit.is_none()
        && options.emit_ir.is_none()
        && options.emit_deps.is_none()
        && args.timings.is_none()
        && options.const_steps.is_none()
        && args.link_libs.is_empty()
        && args.program_args.is_empty()
        && ["CARROT_CODEGEN_UNITS", "CARROT_WHOLE_MODULE", "CARROT_VERIFY_IR"]
            .iter()
            .all(|name| std::env::var_os(name).is_none())
}

/// Reuses the normal checked frontend. `false` means the caller can still compile that same TIR with LLVM;
/// no program has run, and no requested output has been touched. Once object emission succeeds, link/copy
/// failures are ordinary build errors, not a reason to run a second linker or program.
#[cfg(all(feature = "cranelift", target_os = "linux", target_arch = "x86_64"))]
pub(crate) fn try_automatic(
    program: &carrot_tir::Program,
    sources: &carrot_diag::SourceMap,
    loaded: &crate::package::Workspace,
    output: &std::path::Path,
    options: &CompileOptions,
) -> Result<bool, ExitCode> {
    let entry = &loaded.packages[loaded.entry_package];
    let entry_file =
        loaded.packages[..loaded.entry_package].iter().map(|p| p.modules.len()).sum::<usize>() + loaded.entry_module;
    if entry.dir.is_some()
        || entry.modules.len() != 1
        || !program.build_inputs.is_empty()
        || loaded.packages.iter().any(|package| !package.link_libs.is_empty())
        || crate::scripts::is_script(&sources.get(carrot_diag::FileId(entry_file as u32)).text)
    {
        return Ok(false);
    }
    let Ok(work) = crate::TempDir::new() else { return Ok(false) };
    let obj = work.path.join("program.o");
    let opts = carrot_codegen::cranelift::CraneliftOptions {
        overflow_checks: options.profile.overflow_checks,
        debug_assertions: options.profile.debug_assertions,
    };
    let started = std::time::Instant::now();
    if let Err(reason) = carrot_codegen::cranelift::emit_automatic_object(program, sources, &obj, &opts) {
        if options.verbose {
            eprintln!("codegen backend: LLVM (Cranelift not selected: {reason})");
        }
        return Ok(false);
    }
    if options.verbose {
        eprintln!("codegen backend: Cranelift (automatic)");
        eprintln!("phase codegen: {}", crate::format_ms(started.elapsed()));
    }
    let exe = work.path.join("program").with_extension(crate::platform::exe_extension());
    let started = std::time::Instant::now();
    crate::link(&[obj], &exe, &[], &crate::LinkOptions::program(options)).map_err(|message| {
        eprintln!("error: {message}");
        ExitCode::from(2)
    })?;
    if options.verbose {
        eprintln!("phase link: {}", crate::format_ms(started.elapsed()));
    }
    crate::copy_executable(&exe, output)?;
    Ok(true)
}

#[cfg(not(all(feature = "cranelift", target_os = "linux", target_arch = "x86_64")))]
pub(crate) fn try_automatic(
    _program: &carrot_tir::Program,
    _sources: &carrot_diag::SourceMap,
    _loaded: &crate::package::Workspace,
    _output: &std::path::Path,
    _options: &CompileOptions,
) -> Result<bool, ExitCode> {
    Ok(false)
}

fn canonical_runtime_requested() -> bool {
    std::env::var_os("CARROT_CRANELIFT_RUNTIME_EXPERIMENT").as_deref() == Some(std::ffi::OsStr::new("1"))
}

pub(crate) fn dispatch(args: &Args, options: &CompileOptions, argv: &[String], child: bool) -> ExitCode {
    if args.jit && canonical_runtime_requested() {
        return cli::usage_error(&args.command, "the private canonical-runtime experiment is AOT-only");
    }
    if child && !args.jit {
        return cli::usage_error("run", "the JIT child requires `--jit`");
    }
    if args.jit && args.backend == Some(Backend::Llvm) {
        return cli::usage_error("run", "`--jit` requires Cranelift; it cannot be combined with `--backend llvm`");
    }
    if args.release || !matches!(options.profile.name.as_str(), "dev") || options.profile.opt_level.optimized() {
        return cli::usage_error(&args.command, "Cranelift currently supports only the unoptimized dev profile");
    }
    if args.target.extension().and_then(std::ffi::OsStr::to_str) != Some("ct")
        || !args.target.is_file()
        || args.bin_target.is_some()
        || args.bins
        || args.lib_only
        || args.tests
        || args.all_targets
        || args.example.is_some()
        || args.examples
        || !matches!(args.scope, crate::workspace::Scope::Standalone)
    {
        return cli::usage_error(&args.command, "the experimental Cranelift backend requires one standalone .ct file");
    }
    if args.cross.is_some()
        || options.debug
        || options.profile.debug
        || options.strip
        || options.lto
        || options.pgo_generate
        || options.pgo_use.is_some()
        || options.sanitize.instruments()
        || options.sanitize.needs_runtime()
        || options.emit.is_some()
        || options.emit_ir.is_some()
        || options.emit_deps.is_some()
        || args.timings.is_some()
        || !args.link_libs.is_empty()
        || !args.program_args.is_empty()
    {
        return cli::usage_error(
            &args.command,
            "debug, cross, instrumentation, artifact and program-argument options are not supported by this experimental backend",
        );
    }
    let text = match std::fs::read_to_string(&args.target) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("error: cannot read {}: {error}", args.target.display());
            return ExitCode::from(1);
        }
    };
    if crate::scripts::is_script(&text) {
        return cli::usage_error(
            &args.command,
            "the experimental Cranelift backend does not support scripts with manifests or shebangs",
        );
    }
    #[cfg(feature = "cranelift")]
    {
        if args.jit && !child {
            // Keep program aborts, signals and process exits isolated from the command that launched them.
            let status =
                std::env::current_exe().and_then(|exe| Command::new(exe).arg(JIT_CHILD).args(&argv[1..]).status());
            return match status {
                Ok(status) => ExitCode::from(crate::exit_code_of(status)),
                Err(error) => {
                    eprintln!("error: cannot start the Cranelift JIT: {error}");
                    ExitCode::from(2)
                }
            };
        }
        execute(args, options).unwrap_or_else(|code| code)
    }
    #[cfg(not(feature = "cranelift"))]
    {
        let _ = argv;
        eprintln!("error: Cranelift is not built into this driver (build carrot_driver with --features cranelift)");
        ExitCode::from(2)
    }
}

#[cfg(feature = "cranelift")]
fn execute(args: &Args, options: &CompileOptions) -> Result<ExitCode, ExitCode> {
    use carrot_codegen::cranelift;
    use std::{path::Path, time::Instant};

    crate::set_one_shot(true);
    let options = &CompileOptions { run_build_scripts: false, ..options.clone() };
    let crate::FrontEnd { sources, mut program, diags, loaded, files, parsed, script_inputs, rust_libs, .. } =
        crate::open_front_end(&args.target, options, &crate::SourceOverrides::new(), None)?.check(options)?;
    if diags.has_errors() {
        crate::report_errors("compile", &args.target, &diags, &sources, options.diagnostics, None);
        return Err(ExitCode::from(1));
    }
    crate::print_warnings(&diags, &sources, options.diagnostics, options.report_clean);
    let program = program.take().expect("checking without errors produces a program");
    if !script_inputs.is_empty() || !rust_libs.is_empty() {
        return Err(cli::usage_error(&args.command, "this backend cannot link build scripts or Rust interop"));
    }
    let opts = cranelift::CraneliftOptions {
        overflow_checks: options.profile.overflow_checks,
        debug_assertions: options.profile.debug_assertions,
    };
    let fail = |message: String| {
        eprintln!("error: Cranelift: {message}");
        ExitCode::from(1)
    };
    let canonical_runtime = canonical_runtime_requested();
    let started = Instant::now();
    if args.jit {
        // This is the dedicated JIT child. open_front_end().check() ran the checked frontend, including
        // memory checks and const evaluation, and returned no diagnostics errors for this program.
        let code = unsafe { cranelift::run_jit(&program, &sources, &opts) }.map_err(fail)?;
        if options.verbose {
            eprintln!("phase Cranelift JIT compile and run: {}", crate::format_ms(started.elapsed()));
        }
        crate::forget_on_exit((program, sources, loaded, files, parsed));
        return Ok(ExitCode::from(code as u8));
    }
    let work = crate::TempDir::new().map_err(|error| fail(error.to_string()))?;
    let object_extension = if crate::platform::windows() { "obj" } else { "o" };
    let obj = work.path.join("program").with_extension(object_extension);
    let (objects, link_options) = if canonical_runtime {
        let support = work.path.join("process-runtime").with_extension(object_extension);
        cranelift::emit_canonical_process_objects(&program, &sources, &obj, &support, &opts).map_err(fail)?;
        if options.verbose {
            eprintln!("codegen backend: Cranelift (private canonical-runtime AOT probe)");
        }
        (vec![obj, support], crate::LinkOptions::program(options))
    } else {
        cranelift::emit_object(&program, &sources, &obj, &opts).map_err(fail)?;
        (vec![obj], crate::LinkOptions::default())
    };
    if options.verbose {
        eprintln!("phase Cranelift codegen: {}", crate::format_ms(started.elapsed()));
    }
    let exe = work.path.join("program").with_extension(crate::platform::exe_extension());
    let started = Instant::now();
    crate::link(&objects, &exe, &[], &link_options).map_err(fail)?;
    if options.verbose {
        eprintln!("phase link: {}", crate::format_ms(started.elapsed()));
    }
    crate::forget_on_exit((program, sources, files, parsed));
    if args.command == "build" {
        let name = Path::new(&loaded.stem);
        crate::copy_executable(&exe, args.output.as_deref().unwrap_or(name))?;
        return Ok(ExitCode::SUCCESS);
    }
    Command::new(&exe)
        .status()
        .map(|status| ExitCode::from(crate::exit_code_of(status)))
        .map_err(|error| fail(format!("cannot run generated binary: {error}")))
}

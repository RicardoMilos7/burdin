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

pub(crate) fn dispatch(args: &Args, options: &CompileOptions, argv: &[String], child: bool) -> ExitCode {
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
    let obj = work.path.join("program.o");
    cranelift::emit_object(&program, &sources, &obj, &opts).map_err(fail)?;
    if options.verbose {
        eprintln!("phase Cranelift codegen: {}", crate::format_ms(started.elapsed()));
    }
    let exe = work.path.join("program");
    let started = Instant::now();
    crate::link(&[obj], &exe, &[], &crate::LinkOptions::default()).map_err(fail)?;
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

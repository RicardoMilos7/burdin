#![cfg(all(feature = "cranelift", target_os = "linux"))]

use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "carrot-dev-backend-tests-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn driver(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_carrot"));
        command
            .current_dir(&self.0)
            .env("CARROT_HOME", self.0.join("home"))
            .env("CARROT_JOBS", "1")
            .env_remove("CARROT_CRANELIFT_RUNTIME_EXPERIMENT");
        command
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn output(command: &mut Command) -> Output {
    command.output().unwrap()
}

const PROGRAM: &str = include_str!("dev_backend_cases/scalar_calls.ct");
const OWNED_STRING: &str = include_str!("dev_backend_cases/owned_string.ct");

// Explicit modes must provide their own execution marker, not succeed via automatic selection or fallback.
// Match line prefixes rather than timing values.
const LLVM: (&str, &str, &str) = ("LLVM", "--backend=llvm", "phase codegen:");
const AOT: (&str, &str, &str) = ("Cranelift AOT", "--backend=cranelift", "phase Cranelift codegen:");
const JIT: (&str, &str, &str) = ("Cranelift JIT", "--jit", "phase Cranelift JIT compile and run:");
const MODES: [(&str, &str, &str); 3] = [LLVM, AOT, JIT];

fn fixture(program: &str) -> Temp {
    let tmp = Temp::new();
    std::fs::write(tmp.0.join("main.ct"), program).unwrap();
    tmp
}

fn verbose_run(tmp: &Temp, flag: &str) -> Output {
    output(tmp.driver().args(["run", flag, "--offline", "-v", "main.ct"]))
}

fn assert_result(name: &str, mode: &str, result: &Output, code: i32, stdout: &[u8]) {
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(code), "{name} ({mode}): {stderr}");
    assert_eq!(
        result.stdout,
        stdout,
        "{name} ({mode}): unexpected stdout {:?}; stderr:\n{stderr}",
        String::from_utf8_lossy(&result.stdout)
    );
}

fn assert_backend(name: &str, mode: &str, result: &Output, expected_phase: Option<&str>) {
    let stderr = String::from_utf8_lossy(&result.stderr);
    for (_, _, phase) in MODES {
        let seen = stderr.lines().any(|line| line.starts_with(phase));
        assert_eq!(seen, Some(phase) == expected_phase, "{name} ({mode}): phase {phase:?}; stderr:\n{stderr}");
    }
    assert!(!stderr.contains("codegen backend: "), "{name} ({mode}): entered automatic dispatch:\n{stderr}");
}

fn supported(name: &str, program: &str, stdout: &[u8]) {
    let tmp = fixture(program);
    for (mode, flag, phase) in MODES {
        let result = verbose_run(&tmp, flag);
        assert_result(name, mode, &result, 0, stdout);
        assert_backend(name, mode, &result, Some(phase));
    }
}

// This is the explicit parity manifest. Each row generates its own named libtest case.
// Never auto-discover, ignore, or fall back on a fixture that a backend cannot execute.
macro_rules! parity_cases {
    ($($name:ident => ($program:expr, $stdout:expr);)+) => {
        $(
            #[test]
            fn $name() {
                supported(stringify!($name), $program, $stdout);
            }
        )+
    };
}

parity_cases! {
    parity_scalar_calls_and_while => (PROGRAM, b"same output\n");
    parity_loop_break_continue_and_if_value =>
        (include_str!("dev_backend_cases/control_flow.ct"), b"loop and branches\n");
    parity_float_and_integer_widths =>
        (include_str!("dev_backend_cases/numeric_widths.ct"), b"numeric widths\n");
    parity_scalar_borrows_and_short_circuit =>
        (include_str!("dev_backend_cases/scalar_borrows.ct"), b"scalar borrows\n");
    parity_local_copy_arrays =>
        (include_str!("dev_backend_cases/local_arrays.ct"), b"array parity\n");
    parity_local_array_value_copies =>
        (include_str!("dev_backend_cases/local_array_copies.ct"), b"array copy parity\n");
    parity_literal_utf8_stdout =>
        (include_str!("dev_backend_cases/literal_output.ct"), "first 🌱\nsecond line\n".as_bytes());
}

fn unsupported(name: &str, program: &str, llvm_stdout: &[u8], reason: &str) {
    let tmp = fixture(program);
    // Establish that this is a valid, runnable Carrot program, not a generic front-end failure.
    let llvm = verbose_run(&tmp, LLVM.1);
    assert_result(name, LLVM.0, &llvm, 0, llvm_stdout);
    assert_backend(name, LLVM.0, &llvm, Some(LLVM.2));
    for (mode, flag, _) in [AOT, JIT] {
        let rejected = verbose_run(&tmp, flag);
        assert_result(name, mode, &rejected, 1, b"");
        assert_backend(name, mode, &rejected, None);
        let stderr = String::from_utf8_lossy(&rejected.stderr);
        assert!(
            stderr.lines().any(|line| line.starts_with("error: Cranelift: ") && line.contains(reason)),
            "{name} ({mode}): expected Cranelift rejection {reason:?}; stderr:\n{stderr}"
        );
    }
}

#[test]
fn unsupported_owned_string_does_not_run_or_fall_back() {
    unsupported("owned String", OWNED_STRING, b"before owned string\nabc\n", "unsupported experimental Cranelift type");
}

#[test]
fn unsupported_reachable_static_does_not_run_or_fall_back() {
    unsupported(
        "reachable static",
        include_str!("dev_backend_cases/reachable_static.ct"),
        b"before static read\nstatic value\n",
        "static storage is not supported",
    );
}

#[test]
fn explicit_jit_does_not_require_a_system_linker() {
    let tmp = fixture(PROGRAM);
    let jit =
        output(tmp.driver().env("CARROT_CC", tmp.0.join("missing-cc")).args(["run", "--jit", "--offline", "main.ct"]));
    assert_result("missing-cc", "Cranelift JIT", &jit, 0, b"same output\n");
    assert!(jit.stderr.is_empty(), "{}", String::from_utf8_lossy(&jit.stderr));
}

#[test]
fn dev_backend_rejects_release_and_preserves_output_on_unsupported_code() {
    let tmp = fixture(OWNED_STRING);
    let release = output(tmp.driver().args(["run", "--jit", "--release", "--offline", "main.ct"]));
    assert_result("release profile", "Cranelift JIT", &release, 2, b"");
    assert!(String::from_utf8_lossy(&release.stderr).contains("unoptimized dev profile"));

    std::fs::write(tmp.0.join("existing"), b"keep this").unwrap();
    let unsupported =
        output(tmp.driver().args(["build", "--backend", "cranelift", "--offline", "main.ct", "-o", "existing"]));
    assert_result("existing output", "Cranelift AOT", &unsupported, 1, b"");
    assert!(String::from_utf8_lossy(&unsupported.stderr).contains("unsupported experimental Cranelift type"));
    assert_eq!(std::fs::read(tmp.0.join("existing")).unwrap(), b"keep this");
}

#[cfg(target_arch = "x86_64")]
const AUTO_PROGRAM: &str = r#"
fn predicate(bits: u64): bool { (bits & 3) == 3 }
fn main() {
    if !predicate(7) { return }
    println("automatic AOT")
}
"#;

#[test]
#[cfg(target_arch = "x86_64")]
fn automatic_aot_matches_explicit_llvm_and_unsupported_falls_back() {
    let tmp = Temp::new();
    let source = tmp.0.join("main.ct");
    std::fs::write(&source, AUTO_PROGRAM).unwrap();
    let automatic = output(tmp.driver().args(["run", "--offline", "-v", "main.ct"]));
    assert!(automatic.status.success(), "{}", String::from_utf8_lossy(&automatic.stderr));
    assert!(String::from_utf8_lossy(&automatic.stderr).contains("Cranelift (automatic)"));
    let llvm = output(tmp.driver().args(["run", "--backend", "llvm", "--offline", "-v", "main.ct"]));
    assert!(llvm.status.success(), "{}", String::from_utf8_lossy(&llvm.stderr));
    assert!(!String::from_utf8_lossy(&llvm.stderr).contains("Cranelift"));
    assert_eq!(automatic.stdout, llvm.stdout);
    assert_eq!(automatic.stdout, b"automatic AOT\n");

    let built = output(tmp.driver().args(["build", "--offline", "-v", "main.ct", "-o", "standalone"]));
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(String::from_utf8_lossy(&built.stderr).contains("Cranelift (automatic)"));
    assert_eq!(output(&mut Command::new(tmp.0.join("standalone"))).stdout, automatic.stdout);

    // Checked integer additions and assertions are accepted deliberately in explicit mode, but their different
    // failure diagnostics mean that the default must use LLVM. A typed aggregate takes the same fallback.
    std::fs::write(&source, PROGRAM).unwrap();
    let fallback = output(tmp.driver().args(["run", "--offline", "-v", "main.ct"]));
    assert!(fallback.status.success(), "{}", String::from_utf8_lossy(&fallback.stderr));
    assert!(String::from_utf8_lossy(&fallback.stderr).contains("LLVM (Cranelift not selected"));
    assert_eq!(fallback.stdout, b"same output\n");
    std::fs::write(&source, "fn main() { let x = \"abc\".to_string(); println(\"{}\", x) }\n").unwrap();
    let fallback = output(tmp.driver().args(["run", "--offline", "-v", "main.ct"]));
    assert!(fallback.status.success(), "{}", String::from_utf8_lossy(&fallback.stderr));
    assert!(String::from_utf8_lossy(&fallback.stderr).contains("LLVM (Cranelift not selected"));
    assert_eq!(fallback.stdout, b"abc\n");
}

#[test]
#[cfg(target_arch = "x86_64")]
fn automatic_file_cache_is_reused_and_isolated_from_explicit_llvm() {
    let tmp = Temp::new();
    std::fs::write(tmp.0.join("main.ct"), AUTO_PROGRAM).unwrap();
    let first = output(tmp.driver().args(["run", "--offline", "main.ct"]));
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    let missing_cc = tmp.0.join("missing-cc");
    let cached = output(tmp.driver().env("CARROT_CC", &missing_cc).args(["run", "--offline", "main.ct"]));
    assert!(cached.status.success(), "{}", String::from_utf8_lossy(&cached.stderr));
    assert_eq!(cached.stdout, first.stdout);
    let llvm =
        output(tmp.driver().env("CARROT_CC", &missing_cc).args(["run", "--backend=llvm", "--offline", "main.ct"]));
    assert!(!llvm.status.success(), "explicit LLVM cannot take the automatic artifact");
    assert!(llvm.stdout.is_empty());
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_aot_flushes_and_uses_native_panic_header() {
    let tmp = Temp::new();
    let source = tmp.0.join("main.ct");
    let native = |backend: &str| {
        let mut command = tmp.driver();
        if backend == "cranelift" {
            command.env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1");
        }
        output(command.args(["run", "--backend", backend, "--offline", "main.ct"]))
    };
    std::fs::write(
        &source,
        r#"
fn main() {
    print("first ")
    println("♠")
    println("")
    eprint("err")
    eprintln("")
    print("flush on return")
}
"#,
    )
    .unwrap();
    let llvm = native("llvm");
    let canonical = native("cranelift");
    assert!(llvm.status.success(), "{}", String::from_utf8_lossy(&llvm.stderr));
    assert!(canonical.status.success(), "{}", String::from_utf8_lossy(&canonical.stderr));
    assert_eq!(canonical.stdout, "first ♠\n\nflush on return".as_bytes());
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, b"err\n");
    assert_eq!(canonical.stderr, llvm.stderr);

    std::fs::write(
        &source,
        r#"
fn main() {
    print("flush on panic")
    panic("explicit native panic")
}
"#,
    )
    .unwrap();
    let llvm = native("llvm");
    let canonical = native("cranelift");
    assert_eq!(llvm.status.code(), Some(134));
    assert_eq!(canonical.status.code(), llvm.status.code());
    assert_eq!(canonical.stdout, b"flush on panic");
    assert_eq!(canonical.stdout, llvm.stdout);
    // Compare canonical message and snippet; this probe does not promise native unwinding/frame parity.
    let llvm = String::from_utf8_lossy(&llvm.stderr);
    let canonical = String::from_utf8_lossy(&canonical.stderr);
    let llvm = llvm.split("stack backtrace:").next().unwrap();
    let canonical = canonical.split("stack backtrace:").next().unwrap();
    assert!(canonical.contains("panic: explicit native panic"), "{canonical}");
    assert_eq!(canonical, llvm);
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_aot_declines_unmatched_dynamic_panic_without_writing_output() {
    let tmp = Temp::new();
    let source = tmp.0.join("main.ct");
    std::fs::write(
        &source,
        "fn divide(n: i32, d: i32): i32 { n / d }\nfn main() { if divide(6, 2) == 3 { println(\"valid\") } }\n",
    )
    .unwrap();
    let llvm = verbose_run(&tmp, "--backend=llvm");
    assert_result("checked division", "LLVM", &llvm, 0, b"valid\n");
    let expected = tmp.0.join("unchanged");
    std::fs::write(&expected, b"do not replace").unwrap();
    let status = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "build",
        "--backend",
        "cranelift",
        "--offline",
        "main.ct",
        "-o",
        "unchanged",
    ]));
    assert_eq!(status.status.code(), Some(1));
    let diagnostics = String::from_utf8_lossy(&status.stderr);
    assert!(diagnostics.contains("dynamic checked arithmetic or assertions"), "{diagnostics}");
    assert_eq!(std::fs::read(expected).unwrap(), b"do not replace");
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_dynamic_array_place_matches_llvm() {
    let tmp = Temp::new();
    std::fs::write(tmp.0.join("main.ct"), include_str!("dev_backend_cases/dynamic_arrays.ct")).unwrap();
    let llvm = output(tmp.driver().args(["run", "--backend", "llvm", "--offline", "main.ct"]));
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "main.ct",
    ]));
    assert!(llvm.status.success(), "{}", String::from_utf8_lossy(&llvm.stderr));
    assert!(canonical.status.success(), "{}", String::from_utf8_lossy(&canonical.stderr));
    assert_eq!(canonical.stdout, b"dynamic array parity\n");
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, llvm.stderr);
    let unsupported = output(tmp.driver().args(["run", "--backend", "cranelift", "--offline", "main.ct"]));
    assert!(!unsupported.status.success());
    assert!(unsupported.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unsupported.stderr).contains("canonical bounds runtime"));
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_array_bounds_preserves_full_width_panic_details() {
    let tmp = Temp::new();
    let native = |backend| {
        let mut command = tmp.driver();
        if backend == "cranelift" {
            command.env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1");
        }
        output(command.args(["run", "--backend", backend, "--offline", "main.ct"]))
    };
    for (index_expr, index_text) in [("3", "3"), ("negative as usize", "18446744073709551615")] {
        std::fs::write(
            tmp.0.join("main.ct"),
            format!(
                r#"
fn main() {{
    let data: [u64; 3] = [7, 8, 9]
    let negative: i64 = -1
    let index: usize = {index_expr}
    print("flush before bounds panic")
    let item = data[index]
    if item == 9 {{ println("unexpected in-range result") }}
}}
"#
            ),
        )
        .unwrap();
        let llvm = native("llvm");
        let canonical = native("cranelift");
        assert_eq!(llvm.status.code(), Some(134));
        assert_eq!(canonical.status.code(), llvm.status.code(), "{}", String::from_utf8_lossy(&canonical.stderr));
        assert_eq!(canonical.stdout, b"flush before bounds panic");
        assert_eq!(canonical.stdout, llvm.stdout);
        let llvm = String::from_utf8_lossy(&llvm.stderr);
        let canonical = String::from_utf8_lossy(&canonical.stderr);
        let llvm = llvm.split("stack backtrace:").next().unwrap();
        let canonical = canonical.split("stack backtrace:").next().unwrap();
        assert!(
            canonical.contains(&format!("index out of bounds: the index is {index_text} but the length is 3")),
            "{canonical}"
        );
        assert_eq!(canonical, llvm);
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_immutable_literal_str_views_match_llvm() {
    let name = "immutable literal str views";
    let tmp = fixture(include_str!("dev_backend_cases/local_str_views.ct"));
    let expected = "inner ♠\0leaf\n♠\0leaf".as_bytes();
    let llvm = output(tmp.driver().args(["run", "--backend", "llvm", "--offline", "main.ct"]));
    assert_result(name, LLVM.0, &llvm, 0, expected);
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "main.ct",
    ]));
    assert_result(name, "canonical Cranelift AOT", &canonical, 0, expected);
    assert_eq!(canonical.stderr, "♠\0leaf\n".as_bytes());
    assert_eq!(canonical.stderr, llvm.stderr);
    for (mode, flag, _) in [AOT, JIT] {
        let rejected = verbose_run(&tmp, flag);
        assert_result(name, mode, &rejected, 1, b"");
        assert_backend(name, mode, &rejected, None);
        let diagnostics = String::from_utf8_lossy(&rejected.stderr);
        assert!(diagnostics.contains("unsupported experimental Cranelift type `str`"), "{diagnostics}");
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_immutable_literal_str_views_do_not_accept_mutable_storage() {
    let source = r#"
fn main() {
    println("before the mutable view")
    let mut text: str = "initial"
    text = "changed"
    println(text)
}
"#;
    let tmp = fixture(source);
    let llvm = verbose_run(&tmp, LLVM.1);
    assert_result("mutable str view", LLVM.0, &llvm, 0, b"before the mutable view\nchanged\n");
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "main.ct",
    ]));
    assert_result("mutable str view", "canonical Cranelift AOT", &canonical, 1, b"");
    let diagnostics = String::from_utf8_lossy(&canonical.stderr);
    assert!(diagnostics.contains("unsupported experimental Cranelift type `str`"), "{diagnostics}");
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_small_result_layout_matches_llvm() {
    let source = include_str!("dev_backend_cases/local_small_result.ct");
    let tmp = fixture(source);
    let name = "small standard Result";
    let expected = b"construct ok\nzero\nnegative\n";
    let llvm = verbose_run(&tmp, LLVM.1);
    assert_result(name, LLVM.0, &llvm, 0, expected);
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "-v",
        "main.ct",
    ]));
    assert_result(name, "canonical Cranelift AOT", &canonical, 0, expected);
    assert!(String::from_utf8_lossy(&canonical.stderr).contains("private canonical-runtime AOT probe"));
    for (mode, flag, _) in [AOT, JIT] {
        let rejected = verbose_run(&tmp, flag);
        assert_result(name, mode, &rejected, 1, b"");
        assert_backend(name, mode, &rejected, None);
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_small_result_rejects_other_payloads_and_borrows() {
    for source in [
        "fn main() { let value: Result<()> = Result.Ok(()); println(\"ordinary\") }",
        "fn inspect(value: &Result<(), i32>) { println(\"ordinary\") }\nfn main() { let value: Result<(), i32> = Result.Err(8); inspect(&value) }",
    ] {
        let tmp = fixture(source);
        let name = "unsupported Result layout or convention";
        let llvm = verbose_run(&tmp, LLVM.1);
        assert_result(name, LLVM.0, &llvm, 0, b"ordinary\n");
        let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
            "run",
            "--backend",
            "cranelift",
            "--offline",
            "main.ct",
        ]));
        assert_result(name, "canonical Cranelift AOT", &canonical, 1, b"");
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_small_option_layout_matches_llvm() {
    let source = include_str!("dev_backend_cases/local_small_option.ct");
    let tmp = fixture(source);
    let name = "small standard Option";
    let expected = b"none\nzero\nnegative\n";
    let llvm = verbose_run(&tmp, LLVM.1);
    assert_result(name, LLVM.0, &llvm, 0, expected);
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "-v",
        "main.ct",
    ]));
    assert_result(name, "canonical Cranelift AOT", &canonical, 0, expected);
    assert!(String::from_utf8_lossy(&canonical.stderr).contains("private canonical-runtime AOT probe"));
    for (mode, flag, _) in [AOT, JIT] {
        let rejected = verbose_run(&tmp, flag);
        assert_result(name, mode, &rejected, 1, b"");
        assert_backend(name, mode, &rejected, None);
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_small_sum_owned_arguments_match_llvm() {
    let source = include_str!("dev_backend_cases/small_sum_arguments.ct");
    let tmp = fixture(source);
    let name = "owned small sum arguments";
    let expected = b"owned sum arguments\n";
    let llvm = verbose_run(&tmp, LLVM.1);
    assert_result(name, LLVM.0, &llvm, 0, expected);
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "-v",
        "main.ct",
    ]));
    assert_result(name, "canonical Cranelift AOT", &canonical, 0, expected);
    assert!(String::from_utf8_lossy(&canonical.stderr).contains("private canonical-runtime AOT probe"));
}

#[test]
#[cfg(all(target_arch = "x86_64", target_env = "gnu"))]
fn canonical_runtime_small_result_propagation_matches_llvm() {
    let source = include_str!("dev_backend_cases/small_result_propagation.ct");
    let tmp = fixture(source);
    let name = "small Result propagation";
    let expected = b"ok accepted\nreturned\n";
    let llvm = verbose_run(&tmp, LLVM.1);
    assert_result(name, LLVM.0, &llvm, 0, expected);
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "-v",
        "main.ct",
    ]));
    assert_result(name, "canonical Cranelift AOT", &canonical, 0, expected);
    assert!(String::from_utf8_lossy(&canonical.stderr).contains("private canonical-runtime AOT probe"));
}

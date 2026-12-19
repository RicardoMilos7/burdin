//! Native Mac smoke for explicit Cranelift AOT, including the opt-in canonical process support object.
#![cfg(all(feature = "cranelift", target_os = "macos", any(target_arch = "x86_64", target_arch = "aarch64")))]

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Temp(PathBuf);

impl Temp {
    fn new(case: &str) -> Self {
        let path = std::env::temp_dir().join(format!("carrot-clif-macos-aot-{}-{case}", std::process::id()));
        fs::create_dir(&path).expect("create isolated Mac AOT fixture directory");
        Self(path)
    }

    fn write(&self, source: &str) {
        fs::write(self.0.join("main.ct"), source).expect("write fixture");
    }

    fn driver(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_carrot"));
        command
            .current_dir(&self.0)
            .env("CARROT_HOME", self.0.join("home"))
            .env("CARROT_TARGET_DIR", self.0.join("target"))
            .env_remove("CARROT_CRANELIFT_RUNTIME_EXPERIMENT");
        command
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_native_macho(executable: &Path) {
    let mut header = [0; 32];
    File::open(executable).expect("open linked executable").read_exact(&mut header).expect("read Mach-O 64 header");
    let field = |offset: usize| u32::from_le_bytes(header[offset..offset + 4].try_into().unwrap());
    assert_eq!(field(0), 0xfeed_facf, "expected native thin little-endian Mach-O64");
    let cpu = if cfg!(target_arch = "x86_64") { 0x0100_0007 } else { 0x0100_000c };
    assert_eq!(field(4), cpu, "linked Mach-O has the wrong cputype");
    assert_eq!(field(12), 2, "expected MH_EXECUTE, not an object or library");
}

fn build_and_run(temp: &Temp, backend: &str, canonical: bool) -> Output {
    let exe = temp.0.join(backend);
    let mut driver = temp.driver();
    if canonical {
        driver.env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1");
    }
    let build = driver
        .args(["build", "--backend", backend, "--offline", "-v", "-j", "1", "main.ct", "-o"])
        .arg(&exe)
        .output()
        .expect("run feature-enabled driver");
    let log = String::from_utf8_lossy(&build.stderr);
    assert!(build.status.success(), "{backend} build failed: {log}");
    let phase = if backend == "llvm" { "phase codegen:" } else { "phase Cranelift codegen:" };
    assert!(log.lines().any(|line| line.starts_with(phase)), "missing explicit {backend} marker: {log}");
    let backend_marker = log.lines().find(|line| line.starts_with("codegen backend: "));
    assert_eq!(
        backend_marker,
        canonical.then_some("codegen backend: Cranelift (private canonical-runtime AOT probe)"),
        "unexpected backend dispatch: {log}"
    );
    assert!(!log.contains("JIT"), "unexpected JIT dispatch: {log}");
    assert!(log.lines().any(|line| line.starts_with("phase link:")), "missing native link: {log}");
    assert_native_macho(&exe);
    Command::new(&exe).current_dir(&temp.0).output().expect("execute native Mac program")
}

#[test]
fn bare_explicit_aot_builds_and_runs_native_macho() {
    let temp = Temp::new("bare");
    temp.write(include_str!("dev_backend_cases/scalar_borrows.ct"));
    for backend in ["llvm", "cranelift"] {
        let run = build_and_run(&temp, backend, false);
        assert_eq!(run.status.code(), Some(0), "{backend} runtime failure: {}", String::from_utf8_lossy(&run.stderr));
        assert!(run.stderr.is_empty(), "{backend} unexpected runtime stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(run.stdout, b"scalar borrows\n", "{backend} runtime stdout");
    }

    let jit = temp.driver().args(["run", "--jit", "--offline", "main.ct"]).output().expect("check JIT rejection");
    assert!(!jit.status.success() && jit.stdout.is_empty());
    assert!(String::from_utf8_lossy(&jit.stderr).contains("Cranelift JIT requires native Linux"));
    let canonical_jit = temp
        .driver()
        .env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1")
        .args(["run", "--jit", "--offline", "main.ct"])
        .output()
        .expect("check canonical JIT rejection");
    assert!(!canonical_jit.status.success() && canonical_jit.stdout.is_empty());
    assert!(String::from_utf8_lossy(&canonical_jit.stderr).contains("canonical-runtime experiment is AOT-only"));
}

#[test]
fn canonical_aot_matches_native_process_io_and_bounds() {
    let temp = Temp::new("canonical");
    let buffered = r#"
fn main() {
    print("first ")
    println("♠")
    println("")
    eprint("err")
    eprintln("")
    print("flush on return")
}
"#;
    for (source, stdout, stderr) in [
        (buffered, "first ♠\n\nflush on return".as_bytes(), b"err\n".as_slice()),
        (include_str!("dev_backend_cases/dynamic_arrays.ct"), b"dynamic array parity\n", b""),
        (include_str!("dev_backend_cases/local_small_result.ct"), b"construct ok\nzero\nnegative\n", b""),
        (include_str!("dev_backend_cases/local_small_option.ct"), b"none\nzero\nnegative\n", b""),
        (include_str!("dev_backend_cases/small_sum_arguments.ct"), b"owned sum arguments\n", b""),
        (include_str!("dev_backend_cases/small_result_propagation.ct"), b"ok accepted\nreturned\n", b""),
        (
            include_str!("dev_backend_cases/local_str_views.ct"),
            "inner ♠\0leaf\n♠\0leaf".as_bytes(),
            "♠\0leaf\n".as_bytes(),
        ),
    ] {
        temp.write(source);
        let llvm = build_and_run(&temp, "llvm", false);
        let canonical = build_and_run(&temp, "cranelift", true);
        for (backend, run) in [("llvm", llvm), ("cranelift", canonical)] {
            assert_eq!(run.status.code(), Some(0), "{backend}: {}", String::from_utf8_lossy(&run.stderr));
            assert_eq!(run.stdout, stdout, "{backend}");
            assert_eq!(run.stderr, stderr, "{backend}");
        }
    }
}

#[test]
fn canonical_aot_matches_native_panic_header_and_flush() {
    let temp = Temp::new("canonical-panic");
    let explicit = r#"
fn main() {
    print("flush before panic")
    panic("explicit native panic")
}
"#;
    let bounds = r#"
fn main() {
    let data: [u64; 3] = [7, 8, 9]
    let negative: i64 = -1
    let index: usize = negative as usize
    print("flush before panic")
    let item = data[index]
    if item == 9 { println("unexpected in-range result") }
}
"#;
    for (source, message) in [
        (explicit, "panic: explicit native panic"),
        (bounds, "panic: index out of bounds: the index is 18446744073709551615 but the length is 3"),
    ] {
        temp.write(source);
        let llvm = build_and_run(&temp, "llvm", false);
        let canonical = build_and_run(&temp, "cranelift", true);
        const DARWIN_SIGABRT: i32 = 6;
        assert_eq!(llvm.status.signal(), Some(DARWIN_SIGABRT));
        assert_eq!(canonical.status.signal(), llvm.status.signal(), "{}", String::from_utf8_lossy(&canonical.stderr));
        assert_eq!(canonical.stdout, b"flush before panic");
        assert_eq!(canonical.stdout, llvm.stdout);
        // Compare the shared diagnostic header and snippet, not unwind/frame behavior in Cranelift code.
        let llvm = String::from_utf8_lossy(&llvm.stderr);
        let canonical = String::from_utf8_lossy(&canonical.stderr);
        let llvm = llvm.split("stack backtrace:").next().unwrap();
        let canonical = canonical.split("stack backtrace:").next().unwrap();
        assert!(canonical.contains(message), "{canonical}");
        assert_eq!(canonical, llvm);
    }
}

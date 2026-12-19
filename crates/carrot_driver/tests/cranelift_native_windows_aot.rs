//! Native MSVC x64 AOT parity on the existing Windows unit lane; JIT, defaults, and unwinding are out of scope.
#![cfg(all(feature = "cranelift", target_os = "windows", target_arch = "x86_64", target_env = "msvc"))]

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("carrot-windows-clif-{}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn driver(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_carrot"));
        command
            .current_dir(&self.0)
            .env("CARROT_HOME", self.0.join("home"))
            .env("CARROT_TARGET_DIR", self.0.join("target"))
            .env("CARROT_JOBS", "1")
            .env_remove("CARROT_CRANELIFT_RUNTIME_EXPERIMENT");
        command
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn output(command: &mut Command) -> Output {
    command.output().expect("run native driver")
}

fn assert_pe_x64(path: &Path) {
    let mut file = File::open(path).expect("open linked executable");
    let mut dos = [0; 64];
    file.read_exact(&mut dos).unwrap();
    assert_eq!(&dos[..2], b"MZ");
    let pe = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    assert!(u64::from(pe) + 26 <= file.metadata().unwrap().len());
    file.seek(SeekFrom::Start(u64::from(pe))).unwrap();
    let mut header = [0; 26];
    file.read_exact(&mut header).unwrap();
    assert_eq!(&header[..4], b"PE\0\0");
    assert_eq!(u16::from_le_bytes(header[4..6].try_into().unwrap()), 0x8664, "AMD64 machine");
    assert_eq!(u16::from_le_bytes(header[24..26].try_into().unwrap()), 0x20b, "PE32+ image");
}

#[test]
fn explicit_msvc_x64_aot_links_and_preserves_binary_output() {
    let tmp = Temp::new();
    fs::write(
        tmp.0.join("main.ct"),
        r#"
fn mutate(value: &mut i64) { *value ^= 9 }
fn main() {
    let mut value: i64 = 3
    mutate(&mut value)
    if value != 10 { panic("bad scalar borrow") }
    let mut source: [u64; 6] = [1, 2, 3, 4, 5, 6]
    let copy = source
    source[5] = 9
    if copy[5] != 6 { panic("array copy aliased") }
    print("first\0♠")
    println("")
    println("second line")
    eprint("err\0")
    eprintln("♠")
}
"#,
    )
    .unwrap();
    let mut results = Vec::new();
    for (backend, phase) in [("llvm", "phase codegen:"), ("cranelift", "phase Cranelift codegen:")] {
        let build =
            output(tmp.driver().args(["build", "--backend", backend, "--offline", "-v", "main.ct", "-o", backend]));
        let log = String::from_utf8_lossy(&build.stderr);
        assert!(build.status.success(), "{backend}: {log}");
        assert!(log.lines().any(|line| line.starts_with(phase)), "{backend}: {log}");
        assert!(log.lines().any(|line| line.starts_with("phase link:")), "{backend}: {log}");
        assert!(!log.contains("codegen backend: ") && !log.contains("JIT"), "{backend}: {log}");
        let exe = tmp.0.join(backend).with_extension("exe");
        assert_pe_x64(&exe);
        let run = Command::new(exe).output().unwrap();
        assert_eq!(run.status.code(), Some(0), "{backend}: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(run.stdout, "first\0♠\nsecond line\n".as_bytes());
        assert_eq!(run.stderr, "err\0♠\n".as_bytes());
        results.push((run.stdout, run.stderr));
    }
    assert_eq!(results[0], results[1]);
}

#[test]
fn windows_does_not_enable_jit_or_replace_output_on_unsupported_code() {
    let tmp = Temp::new();
    fs::write(tmp.0.join("main.ct"), "fn main() { println(\"safe\") }\n").unwrap();
    let jit = output(tmp.driver().args(["run", "--jit", "--offline", "main.ct"]));
    assert!(!jit.status.success());
    assert!(jit.stdout.is_empty());
    assert!(String::from_utf8_lossy(&jit.stderr).contains("JIT requires native Linux"));
    let canonical_jit = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--jit",
        "--offline",
        "main.ct",
    ]));
    assert!(!canonical_jit.status.success());
    assert!(canonical_jit.stdout.is_empty());
    assert!(String::from_utf8_lossy(&canonical_jit.stderr).contains("AOT-only"));

    fs::write(tmp.0.join("main.ct"), include_str!("dev_backend_cases/owned_string.ct")).unwrap();
    fs::write(tmp.0.join("keep.exe"), b"not replaced").unwrap();
    let rejected = output(tmp.driver().args(["build", "--backend", "cranelift", "--offline", "main.ct", "-o", "keep"]));
    assert_eq!(rejected.status.code(), Some(1));
    assert!(rejected.stdout.is_empty());
    assert_eq!(fs::read(tmp.0.join("keep.exe")).unwrap(), b"not replaced");
}

fn run_native_runtime_pair(source: &str) -> (Output, Output) {
    let tmp = Temp::new();
    fs::write(tmp.0.join("main.ct"), source).unwrap();
    let run = |backend: &str, phase: &str| {
        let canonical = backend == "cranelift";
        let mut driver = tmp.driver();
        if canonical {
            driver.env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1");
        }
        let build = output(driver.args(["build", "--backend", backend, "--offline", "-v", "main.ct", "-o", backend]));
        let log = String::from_utf8_lossy(&build.stderr);
        assert!(build.status.success(), "{backend}: {log}");
        assert!(log.lines().any(|line| line.starts_with(phase)), "{backend}: {log}");
        assert!(log.lines().any(|line| line.starts_with("phase link:")), "{backend}: {log}");
        assert_eq!(log.contains("private canonical-runtime AOT probe"), canonical, "{backend}: {log}");
        let exe = tmp.0.join(backend).with_extension("exe");
        assert_pe_x64(&exe);
        Command::new(exe).output().unwrap()
    };
    (run("llvm", "phase codegen:"), run("cranelift", "phase Cranelift codegen:"))
}

#[test]
fn canonical_windows_x64_dynamic_places_and_binary_flush_match_llvm() {
    let source = include_str!("dev_backend_cases/dynamic_arrays.ct");
    let source = source.replace(
        "println(\"dynamic array parity\")",
        r#"println("dynamic array parity")
    print("body\0♠")
    eprint("err\0")
    eprintln("♠")"#,
    );
    let (llvm, canonical) = run_native_runtime_pair(&source);
    assert!(llvm.status.success() && canonical.status.success());
    assert_eq!(llvm.stdout, b"dynamic array parity\nbody\0\xE2\x99\xA0");
    assert_eq!(llvm.stderr, b"err\0\xE2\x99\xA0\n");
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, llvm.stderr);
}

#[test]
fn canonical_windows_x64_literal_str_views_match_llvm() {
    let (llvm, canonical) = run_native_runtime_pair(include_str!("dev_backend_cases/local_str_views.ct"));
    assert!(llvm.status.success() && canonical.status.success());
    assert_eq!(llvm.stdout, "inner ♠\0leaf\n♠\0leaf".as_bytes());
    assert_eq!(llvm.stderr, "♠\0leaf\n".as_bytes());
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, llvm.stderr);
}

#[test]
fn canonical_windows_x64_small_result_matches_llvm() {
    let (llvm, canonical) = run_native_runtime_pair(include_str!("dev_backend_cases/local_small_result.ct"));
    assert!(llvm.status.success() && canonical.status.success());
    assert_eq!(llvm.stdout, b"construct ok\nzero\nnegative\n");
    assert!(llvm.stderr.is_empty());
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, llvm.stderr);
}

#[test]
fn canonical_windows_x64_small_option_matches_llvm() {
    let (llvm, canonical) = run_native_runtime_pair(include_str!("dev_backend_cases/local_small_option.ct"));
    assert!(llvm.status.success() && canonical.status.success());
    assert_eq!(llvm.stdout, b"none\nzero\nnegative\n");
    assert!(llvm.stderr.is_empty());
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, llvm.stderr);
}

#[test]
fn canonical_windows_x64_owned_sum_arguments_match_llvm() {
    let (llvm, canonical) = run_native_runtime_pair(include_str!("dev_backend_cases/small_sum_arguments.ct"));
    assert!(llvm.status.success() && canonical.status.success());
    assert_eq!(llvm.stdout, b"owned sum arguments\n");
    assert!(llvm.stderr.is_empty());
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, llvm.stderr);
}

#[test]
fn canonical_windows_x64_small_result_propagation_matches_llvm() {
    let (llvm, canonical) = run_native_runtime_pair(include_str!("dev_backend_cases/small_result_propagation.ct"));
    assert!(llvm.status.success() && canonical.status.success());
    assert_eq!(llvm.stdout, b"ok accepted\nreturned\n");
    assert!(llvm.stderr.is_empty());
    assert_eq!(canonical.stdout, llvm.stdout);
    assert_eq!(canonical.stderr, llvm.stderr);
}

#[test]
fn canonical_windows_x64_panic_keeps_header_and_flush_without_frame_walk() {
    for (source, message) in [
        (r#"fn main() { print("before\0"); panic("explicit native panic") }"#, "explicit native panic"),
        (
            r#"
fn pick(index: usize) {
    let data: [u64; 3] = [7, 8, 9]
    let item = data[index]
    if item == 9 { println("unexpected in range") }
}
fn main() { print("before\0"); pick(3) }
"#,
            "index out of bounds: the index is 3 but the length is 3",
        ),
    ] {
        let (llvm, canonical) = run_native_runtime_pair(source);
        assert!(!llvm.status.success() && !canonical.status.success());
        assert_eq!(canonical.status.code(), llvm.status.code());
        assert_eq!(canonical.stdout, b"before\0");
        assert_eq!(canonical.stdout, llvm.stdout);
        let llvm = String::from_utf8_lossy(&llvm.stderr);
        let canonical = String::from_utf8_lossy(&canonical.stderr);
        assert!(!canonical.contains("stack backtrace:"), "{canonical}");
        assert!(canonical.contains(message), "{canonical}");
        assert_eq!(canonical, llvm.split("stack backtrace:").next().unwrap());
    }
}

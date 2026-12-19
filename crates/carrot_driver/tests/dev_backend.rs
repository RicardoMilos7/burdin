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
        command.current_dir(&self.0).env("CARROT_HOME", self.0.join("home")).env("CARROT_JOBS", "1");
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

const PROGRAM: &str = r#"
fn sum(n: i64): i64 {
    let mut total: i64 = 0
    let mut i: i64 = 0
    while i < n {
        total += i
        i += 1
    }
    total
}

fn main() {
    assert(sum(6) == 15)
    println("same output")
}
"#;

#[test]
fn explicit_aot_and_jit_match_llvm() {
    let tmp = Temp::new();
    std::fs::write(tmp.0.join("main.ct"), PROGRAM).unwrap();

    let llvm = output(tmp.driver().args(["run", "--backend", "llvm", "--offline", "main.ct"]));
    assert!(llvm.status.success(), "{}", String::from_utf8_lossy(&llvm.stderr));
    for args in
        [&["run", "--backend=cranelift", "--offline", "main.ct"][..], &["run", "--jit", "--offline", "main.ct"][..]]
    {
        let native = output(tmp.driver().args(args));
        assert!(native.status.success(), "{}", String::from_utf8_lossy(&native.stderr));
        assert_eq!(native.stdout, llvm.stdout);
        assert!(native.stderr.is_empty(), "{}", String::from_utf8_lossy(&native.stderr));
    }

    // Explicit JIT does not require the system linker or compiler driver.
    let jit =
        output(tmp.driver().env("CARROT_CC", tmp.0.join("missing-cc")).args(["run", "--jit", "--offline", "main.ct"]));
    assert!(jit.status.success(), "{}", String::from_utf8_lossy(&jit.stderr));
    assert_eq!(jit.stdout, b"same output\n");
}

#[test]
fn dev_backend_rejects_release_and_preserves_output_on_unsupported_code() {
    let tmp = Temp::new();
    // A runtime-owned aggregate is deliberately outside this first closed subset.
    std::fs::write(tmp.0.join("main.ct"), "fn main() { let x = \"abc\".to_string(); println(\"{}\", x) }\n").unwrap();
    let release = output(tmp.driver().args(["run", "--jit", "--release", "--offline", "main.ct"]));
    assert_eq!(release.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&release.stderr).contains("unoptimized dev profile"));

    std::fs::write(tmp.0.join("existing"), b"keep this").unwrap();
    let unsupported =
        output(tmp.driver().args(["build", "--backend", "cranelift", "--offline", "main.ct", "-o", "existing"]));
    assert_eq!(unsupported.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unsupported.stderr).contains("Cranelift"));
    assert_eq!(std::fs::read(tmp.0.join("existing")).unwrap(), b"keep this");
}

#[test]
fn jit_rejects_reachable_static_access_before_running() {
    let tmp = Temp::new();
    std::fs::write(
        tmp.0.join("main.ct"),
        "static ANSWER: i64 = 42\nfn main() { if ANSWER == 42 { println(\"static value\") } }\n",
    )
    .unwrap();
    let normal = output(tmp.driver().args(["run", "--offline", "main.ct"]));
    assert!(normal.status.success(), "{}", String::from_utf8_lossy(&normal.stderr));
    assert_eq!(normal.stdout, b"static value\n");
    let jit = output(tmp.driver().args(["run", "--jit", "--offline", "main.ct"]));
    assert_eq!(jit.status.code(), Some(1));
    let diagnostics = String::from_utf8_lossy(&jit.stderr);
    assert!(diagnostics.contains("static"), "{diagnostics}");
    assert!(jit.stdout.is_empty());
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

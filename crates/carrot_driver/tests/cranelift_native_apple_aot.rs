//! Native Mac smoke for bare explicit Cranelift AOT. Neither a release test nor evidence for JIT or runtime parity.
#![cfg(all(feature = "cranelift", target_os = "macos", any(target_arch = "x86_64", target_arch = "aarch64")))]

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("carrot-clif-macos-aot-{}", std::process::id()));
        fs::create_dir(&path).expect("create isolated Mac AOT fixture directory");
        fs::write(path.join("main.ct"), include_str!("dev_backend_cases/scalar_borrows.ct")).expect("write fixture");
        Self(path)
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

#[test]
fn bare_explicit_aot_builds_and_runs_native_macho() {
    let temp = Temp::new();
    for (backend, phase) in [("llvm", "phase codegen:"), ("cranelift", "phase Cranelift codegen:")] {
        let exe = temp.0.join(backend);
        let build = temp
            .driver()
            .args(["build", "--backend", backend, "--offline", "-v", "-j", "1", "main.ct", "-o"])
            .arg(&exe)
            .output()
            .expect("run feature-enabled driver");
        let log = String::from_utf8_lossy(&build.stderr);
        assert!(build.status.success(), "{backend} build failed: {log}");
        assert!(log.lines().any(|line| line.starts_with(phase)), "missing explicit {backend} marker: {log}");
        assert!(!log.contains("codegen backend: ") && !log.contains("JIT"), "unexpected backend dispatch: {log}");
        assert!(log.lines().any(|line| line.starts_with("phase link:")), "missing native link: {log}");
        assert_native_macho(&exe);
        let run = Command::new(&exe).output().expect("execute native Mac program");
        assert_eq!(run.status.code(), Some(0), "{backend} runtime failure: {}", String::from_utf8_lossy(&run.stderr));
        assert!(run.stderr.is_empty(), "{backend} unexpected runtime stderr: {}", String::from_utf8_lossy(&run.stderr));
        assert_eq!(run.stdout, b"scalar borrows\n", "{backend} runtime stdout");
    }

    let jit = temp.driver().args(["run", "--jit", "--offline", "main.ct"]).output().expect("check JIT rejection");
    assert!(!jit.status.success() && jit.stdout.is_empty());
    assert!(String::from_utf8_lossy(&jit.stderr).contains("Cranelift JIT requires native Linux"));
    let canonical = temp
        .driver()
        .env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1")
        .args(["build", "--backend", "cranelift", "--offline", "main.ct", "-o", "canonical"])
        .output()
        .expect("check canonical runtime rejection");
    assert!(!canonical.status.success() && !temp.0.join("canonical").exists());
    assert!(String::from_utf8_lossy(&canonical.stderr).contains("requires native Linux GNU x86-64"));
}

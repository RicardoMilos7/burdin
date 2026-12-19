//! Explicit bare AOT proof on the existing native MSVC x64 CI lane; no JIT/default/runtime migration claim.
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
fn windows_does_not_enable_jit_canonical_or_unsupported_output() {
    let tmp = Temp::new();
    fs::write(tmp.0.join("main.ct"), "fn main() { println(\"safe\") }\n").unwrap();
    let jit = output(tmp.driver().args(["run", "--jit", "--offline", "main.ct"]));
    assert!(!jit.status.success());
    assert!(jit.stdout.is_empty());
    assert!(String::from_utf8_lossy(&jit.stderr).contains("JIT requires native Linux"));
    let canonical = output(tmp.driver().env("CARROT_CRANELIFT_RUNTIME_EXPERIMENT", "1").args([
        "run",
        "--backend",
        "cranelift",
        "--offline",
        "main.ct",
    ]));
    assert!(!canonical.status.success());
    assert!(canonical.stdout.is_empty());
    assert!(String::from_utf8_lossy(&canonical.stderr).contains("runtime probe requires native Linux"));

    fs::write(tmp.0.join("main.ct"), include_str!("dev_backend_cases/owned_string.ct")).unwrap();
    fs::write(tmp.0.join("keep.exe"), b"not replaced").unwrap();
    let rejected = output(tmp.driver().args(["build", "--backend", "cranelift", "--offline", "main.ct", "-o", "keep"]));
    assert_eq!(rejected.status.code(), Some(1));
    assert!(rejected.stdout.is_empty());
    assert_eq!(fs::read(tmp.0.join("keep.exe")).unwrap(), b"not replaced");
}

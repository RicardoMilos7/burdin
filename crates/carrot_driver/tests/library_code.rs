//! The libraries' compiled code (`spec/ctlib.md`, CL14): made once, linked by every development build that can, and
//! the same program as compiling the libraries with it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// What crosses the line between the program and the archive: output from both sides in order, a library's static set
/// through one library function and read by another, a type's identity, a closure and a user type given to library
/// generics, an instance both sides use, and the task runtime.
const PROGRAM: &str = r#"
use std.task
use std.time.{Duration, Instant, advance_virtual_time, enable_virtual_time}

struct Named: Eq, Ord {
    name: String
}

Named: Drop {
    fn drop(&mut self) {
        println("drop {self.name}")
    }
}


fn io_error(): AnyError {
    IoError.Read { path: "cfg".to_string(), kind: IoErrorKind.NotFound, os_code: Option.None }
}

fn main() {
    let words = "b a c".split(" ").map(|w| w.to_string()).collect<List<String>>()
    println("{words.len()} {words[0]}")
    enable_virtual_time()
    let start = Instant.now()
    advance_virtual_time(Duration.from_millis(25))
    println("{start.elapsed().as_millis()}")
    println("{io_error().is<IoError>()}")
    let mut names: List<Named> = List.new()
    names.push(Named { name: "two".to_string() })
    names.push(Named { name: "one".to_string() })
    names.sort()
    println("{names[0].name}")
    let h = task.spawn(|| 20 + 22)
    println("{h.join()}")
}
"#;

const BASE: &str = r#"
priv fn helper(n: i64): i64 {
    n * 2
}

fn scaled(n: i64): i64 {
    helper(n) + 1
}

fn largest<T: Ord + Copy>(a: T, b: T): T {
    if a > b { a } else { b }
}
"#;

const MIDDLE: &str = r#"
use base.{scaled, largest}

fn summed(n: i64): i64 {
    let mut total: i64 = 0
    for i in 0..n {
        total += scaled(i)
    }
    largest(total, 10)
}
"#;

const APP: &str = r#"
use base.largest
use middle.summed

fn main() {
    println("{summed(5)} {largest(1, 2)}")
}
"#;

const TESTS: &str = r#"
test "passes" {
    let text = "a,b".split(",").map(|w| w.to_string()).collect<List<String>>()
    assert(text.len() == 2)?
}

test "leaks" {
    unsafe {
        let p = __alloc(16, 8)
        assert(p != CPtr.null())?
    }
}
"#;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> TempDir {
        let path = std::env::temp_dir().join(format!("carrot-library-code-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create a temporary directory");
        TempDir(path)
    }

    fn carrot(&self, args: &[&str], inline: bool) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_carrot"));
        command.args(args).current_dir(&self.0).env("CARROT_HOME", self.0.join("home"));
        for name in ["CARROT_NO_LIBRARY_CODE", "CARROT_NO_STD_CACHE", "CARROT_STD_CACHE_DIR"] {
            command.env_remove(name);
        }
        if inline {
            command.env("CARROT_NO_LIBRARY_CODE", "1");
        }
        command.output().expect("run carrot")
    }

    /// The archives in the cache.
    fn archives(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(self.0.join("home/cache/std/libraries")) else { return Vec::new() };
        let mut found: Vec<PathBuf> = entries
            .map(|e| e.expect("read the cache").path())
            .filter(|p| p.extension().is_some_and(|e| e == "lib" || e == "a"))
            .collect();
        found.sort();
        found
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("create the directory");
        fs::write(path, text).expect("write a source file");
    }

    /// Builds the package `app`, and gives the log of the phases and what the program prints.
    fn build_app(&self, inline: bool) -> (String, String) {
        let exe = self.0.join(if cfg!(windows) { "app.exe" } else { "app.out" });
        let out = self.carrot(&["build", "-v", "app", "-o", exe.to_str().expect("a UTF-8 path")], inline);
        let log = text(&out.stderr);
        assert!(out.status.success(), "{log}");
        (log, run(&exe))
    }
}

/// `app` uses `middle`, which uses `base`.
fn workspace(tag: &str) -> TempDir {
    let dir = TempDir::new(tag);
    dir.write("base/carrot.toml", "[package]\nname = \"base\"\nversion = \"0.1.0\"\nedition = \"2027\"\n");
    dir.write("base/src/base.ct", BASE);
    dir.write(
        "middle/carrot.toml",
        "[package]\nname = \"middle\"\nversion = \"0.1.0\"\nedition = \"2027\"\n\n[dependencies]\nbase = { path = \"../base\" }\n",
    );
    dir.write("middle/src/middle.ct", MIDDLE);
    dir.write(
        "app/carrot.toml",
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2027\"\n\n[dependencies]\nmiddle = { path = \"../middle\" }\nbase = { path = \"../base\" }\n",
    );
    dir.write("app/src/main.ct", APP);
    dir
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn run(exe: &Path) -> String {
    let out = Command::new(exe).output().expect("run the program");
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    text(&out.stdout)
}

#[test]
fn the_archive_is_made_once_and_gives_the_same_program() {
    let dir = TempDir::new("build");
    fs::write(dir.0.join("main.ct"), PROGRAM).expect("write the program");
    let exe = dir.0.join(if cfg!(windows) { "main.exe" } else { "main" });
    let output = exe.to_str().expect("a UTF-8 path");
    let mut printed = Vec::new();
    for inline in [true, false, false] {
        let out = dir.carrot(&["build", "-v", "main.ct", "-o", output], inline);
        let log = text(&out.stderr);
        assert!(out.status.success(), "{log}");
        // The first build that may use the archive makes it, and no other does.
        assert_eq!(log.contains("phase library code `std`:"), !inline && printed.len() == 1, "{log}");
        assert_eq!(dir.archives().len(), usize::from(!inline), "{log}");
        printed.push(run(&exe));
    }
    assert_eq!(printed[0], "3 b\n25\ntrue\none\n42\ndrop one\ndrop two\n");
    assert_eq!(printed[1], printed[0]);
    assert_eq!(printed[2], printed[0]);
    // An optimized build has an optimized archive.
    for _ in 0..2 {
        let out = dir.carrot(&["build", "--release", "-v", "main.ct", "-o", output], false);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert_eq!(dir.archives().len(), 2);
        assert_eq!(run(&exe), printed[0]);
    }
}

#[test]
fn native_entry_passes_args_and_flushes_output_inline_and_from_std_archive() {
    let dir = TempDir::new("process-io-abi");
    dir.write(
        "main.ct",
        r#"
use std.env
fn main() {
    let args = env.args()
    println("argc={args.len()}")
    print(args[1].as_str())
    print("|")
    print(args[2].as_str())
    eprint("stderr")
}
"#,
    );
    let exe = dir.0.join(if cfg!(windows) { "process-io.exe" } else { "process-io" });
    for inline in [true, false] {
        let output = dir.carrot(&["build", "--backend", "llvm", "-v", "main.ct", "-o", exe.to_str().unwrap()], inline);
        let log = text(&output.stderr);
        assert!(output.status.success(), "{log}");
        assert_eq!(log.contains("phase library code `std`:"), !inline, "{log}");
        let run = Command::new(&exe).args(["first arg", "second"]).output().expect("run process I/O fixture");
        assert!(run.status.success(), "{}", text(&run.stderr));
        assert_eq!(run.stdout, b"argc=3\nfirst arg|second");
        assert_eq!(run.stderr, b"stderr");
    }
}

#[test]
fn debug_and_release_share_checked_libraries_but_not_error_traces() {
    // Exercise both orders: a library first checked without traces must retain every location for a later build.
    for release_first in [false, true] {
        let dir = workspace(if release_first { "release-first" } else { "debug-first" });
        if release_first {
            // With identical optimization and overflow settings, only debug-assertions (ERR7) separates archives.
            let manifest = fs::read_to_string(dir.0.join("app/carrot.toml")).unwrap();
            dir.write(
                "app/carrot.toml",
                &format!("{manifest}\n[profile.release]\nopt-level = 0\noverflow-checks = true\n"),
            );
        }
        dir.write(
            "base/src/base.ct",
            r#"fn read(): Result<i32, IoError> {
    Result.Err(IoError.Read { path: "cfg".to_string(), kind: IoErrorKind.NotFound, os_code: Option.None })
}

fn load(): Result<i32> {
    let n = read().context("loading")?
    Result.Ok(n)
}
"#,
        );
        dir.write(
            "middle/src/middle.ct",
            "use base.load\n\nfn fetch(): Result<i32> {\n    let n = load()?\n    Result.Ok(n)\n}\n",
        );
        dir.write(
            "app/src/main.ct",
            r#"use middle.fetch

fn main() {
    match fetch() {
        Result.Ok(_) => println("ok"),
        Result.Err(e) => {
            println("{e}")
            for f in e.frames {
                println("{f.func} {f.line}:{f.col}")
            }
        }
    }
}
"#,
        );
        let exe = dir.0.join(format!("out{}", std::env::consts::EXE_SUFFIX));
        for (i, release) in [release_first, !release_first].into_iter().enumerate() {
            let mut args = vec!["build", "-v", "app", "-o", exe.to_str().expect("a UTF-8 path")];
            if release {
                args.push("--release");
            }
            let out = dir.carrot(&args, false);
            let log = text(&out.stderr);
            assert!(out.status.success(), "{log}");
            assert_eq!(made(&log), ["std", "base", "middle"], "{log}");
            assert_eq!(dir.archives().len(), 3 * (i + 1), "{log}");
            if i == 1 {
                // Only main.ct is parsed. The library ASTs and their checked bodies come from the first build.
                assert!(log.contains("  parse (1 files):"), "{log}");
            }
            let mut libraries: Vec<_> = fs::read_dir(dir.0.join("home/cache/std/libraries"))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|name| name.ends_with(".ctlib"))
                .map(|name| name.split_once('-').unwrap().0.to_string())
                .collect();
            libraries.sort();
            assert_eq!(libraries, ["base", "middle", "std"], "{log}");
            let frames = if release { "" } else { "load 6:13\nload 6:38\nfetch 4:19\n" };
            assert_eq!(run(&exe), format!("loading: cannot read cfg: not found\n{frames}"), "{log}");
        }
    }
}

#[test]
fn a_test_build_has_an_archive_with_the_checking_allocator() {
    let dir = TempDir::new("test");
    fs::write(dir.0.join("main.ct"), TESTS).expect("write the tests");
    for _ in 0..2 {
        let out = dir.carrot(&["test", "main.ct"], false);
        let log = text(&out.stdout) + &text(&out.stderr);
        assert!(!out.status.success(), "{log}");
        // The buffer a library function allocated is the one the program's runtime reports.
        assert!(log.contains("1 passed") && log.contains("1 failed") && log.contains("leak"), "{log}");
        assert_eq!(dir.archives().len(), 1, "{log}");
    }
}

#[test]
fn a_damaged_cache_directory_does_not_fail_the_build() {
    let dir = TempDir::new("blocked");
    fs::write(dir.0.join("main.ct"), "fn main() {\n    println(\"ok\")\n}\n").expect("write the program");
    // A file where the cache directory should be: nothing can be stored.
    fs::write(dir.0.join("home"), "").expect("write the file");
    let exe = dir.0.join(if cfg!(windows) { "main.exe" } else { "main" });
    let out = dir.carrot(&["build", "-v", "main.ct", "-o", exe.to_str().expect("a UTF-8 path")], false);
    let log = text(&out.stderr);
    assert!(out.status.success(), "{log}");
    assert!(log.contains("phase library code `std`: not kept:"), "{log}");
    assert_eq!(run(&exe), "ok\n");
}

/// The packages whose checks or code generation ran, by the `-v` log: an archive that was made names its library.
fn made(log: &str) -> Vec<&str> {
    let names = log.lines().filter_map(|line| line.strip_prefix("phase library code `")?.split_once('`'));
    names.map(|(name, _)| name).collect()
}

const RELINKED: &str = "only private bodies of dependencies changed";

#[test]
fn an_edit_in_a_private_body_of_a_dependency_compiles_that_package_and_links() {
    let dir = workspace("relink");
    let (log, printed) = dir.build_app(false);
    assert_eq!(made(&log), ["std", "base", "middle"], "{log}");
    assert_eq!(printed, "25 2\n");

    // `middle` and `app` see the same interface: neither is checked or compiled.
    dir.write("base/src/base.ct", &BASE.replace("n * 2", "n * 3"));
    let (log, printed) = dir.build_app(false);
    assert_eq!(made(&log), ["base"], "{log}");
    assert!(log.contains(RELINKED) && !log.contains("phase codegen"), "{log}");
    assert_eq!(printed, "35 2\n");
    assert_eq!(dir.build_app(true).1, printed, "the same program as without the archives");

    // Back to a version that has an archive: only the link runs.
    dir.write("base/src/base.ct", BASE);
    let (log, printed) = dir.build_app(false);
    assert_eq!((made(&log), printed.as_str()), (vec![], "25 2\n"), "{log}");

    // An edit in `middle` leaves `base` alone.
    dir.write("middle/src/middle.ct", &MIDDLE.replace("i64 = 0", "i64 = 100"));
    let (log, printed) = dir.build_app(false);
    assert_eq!((made(&log), printed.as_str()), (vec!["middle"], "125 2\n"), "{log}");
    assert!(log.contains(RELINKED), "{log}");
}

#[test]
fn a_change_dependents_can_see_compiles_them_again() {
    let dir = workspace("interface");
    assert_eq!(dir.build_app(false).1, "25 2\n");
    // A generic body is compiled into the packages that use it.
    dir.write("base/src/base.ct", &BASE.replace("a > b", "a < b"));
    let (log, printed) = dir.build_app(false);
    assert!(!log.contains(RELINKED) && made(&log).contains(&"middle"), "{log}");
    assert_eq!(printed, "10 1\n");
    // A signature: the error is in the dependent, as in a build without libraries.
    dir.write(
        "base/src/base.ct",
        &BASE.replace("scaled(n: i64)", "scaled(n: String)").replace("helper(n)", "helper(1)"),
    );
    let out = dir.carrot(&["build", "app", "-o", "bad"], false);
    let log = text(&out.stderr);
    assert!(!out.status.success() && log.contains("middle") && log.contains("E0003"), "{log}");
    assert_eq!(log, text(&dir.carrot(&["build", "app", "-o", "bad"], true).stderr));
    // An error in a private body is reported too.
    dir.write("base/src/base.ct", &BASE.replace("n * 2", "\"two\""));
    let out = dir.carrot(&["build", "app", "-o", "bad"], false);
    assert!(!out.status.success() && text(&out.stderr).contains("base"), "{}", text(&out.stderr));
}

#[test]
fn a_constant_made_by_a_dependencys_private_body_follows_it() {
    let dir = workspace("const");
    let app = APP.replace("fn main", "const FIXED: i64 = summed(5)\n\nfn main").replace("{summed(5)}", "{FIXED}");
    dir.write("app/src/main.ct", &app);
    assert_eq!(dir.build_app(false).1, "25 2\n");
    dir.write("base/src/base.ct", &BASE.replace("n * 2", "n * 3"));
    let (log, printed) = dir.build_app(false);
    assert_eq!(printed, "35 2\n", "{log}");
    assert!(!log.contains(RELINKED), "{log}");
}

#[test]
fn builds_at_the_same_time_share_one_cache() {
    let dir = workspace("concurrent");
    // Each builder has a program and a target directory of its own; the libraries are shared, and one is edited.
    let builders = 6;
    for i in 0..builders {
        let manifest = fs::read_to_string(dir.0.join("app/carrot.toml")).expect("read the manifest");
        dir.write(&format!("app{i}/carrot.toml"), &manifest.replace("\"app\"", &format!("\"app{i}\"")));
        dir.write(&format!("app{i}/src/main.ct"), &APP.replace("(1, 2)", &format!("({i}, 0)")));
    }
    for round in 2..4 {
        dir.write("base/src/base.ct", &BASE.replace("n * 2", &format!("n * {round}")));
        std::thread::scope(|scope| {
            for i in 0..builders {
                let dir = &dir;
                scope.spawn(move || {
                    let exe = dir.0.join(format!("out{i}{}", std::env::consts::EXE_SUFFIX));
                    let args = ["build", &format!("app{i}"), "-o", exe.to_str().expect("a UTF-8 path")];
                    let out = dir.carrot(&args, false);
                    assert!(out.status.success(), "{}", text(&out.stderr));
                    assert_eq!(run(&exe), format!("{} {i}\n", 5 + 10 * round));
                });
            }
        });
    }
    // Nothing is left half written.
    let left = fs::read_dir(dir.0.join("home/cache/std/libraries")).expect("read the cache");
    for entry in left {
        let name = entry.expect("read the cache").file_name().to_string_lossy().to_string();
        let known = [".ctlib", ".code", ".lib", ".a"].iter().any(|end| name.ends_with(end));
        assert!(known, "{name}");
    }
}

#[test]
fn a_package_with_a_module_named_like_a_dependency_links() {
    let dir = workspace("names");
    dir.write("app/src/base.ct", "fn scaled(n: i64): i64 {\n    n + 1000\n}\n");
    dir.write(
        "app/src/main.ct",
        "use base.scaled\nuse middle.summed\n\nfn main() {\n    println(\"{scaled(1)} {summed(5)}\")\n}\n",
    );
    let (log, printed) = dir.build_app(false);
    assert_eq!(printed, "1001 25\n", "{log}");
    assert_eq!(dir.build_app(true).1, printed);
}

#[test]
fn a_packaged_compiler_uses_the_std_it_came_with() {
    let dir = TempDir::new("packaged");
    dir.write("main.ct", "fn main() {\n    println(\"ok\")\n}\n");
    let compiler = Path::new(env!("CARGO_BIN_EXE_carrot"));
    let bytes = fs::read(compiler).expect("read the compiler");
    let identity = format!("{} {}\n", bytes.len(), carrot_sha256::hex(&bytes));
    let name = compiler.file_name().expect("a file name");
    let carrot = |release: &str, variables: &[(&str, PathBuf)]| {
        let exe = dir.0.join(if cfg!(windows) { "main.exe" } else { "main" });
        let mut command = Command::new(dir.0.join(release).join(name));
        command.args(["build", "-v", "main.ct", "-o"]).arg(&exe).current_dir(&dir.0);
        command
            .env_remove("CARROT_NO_LIBRARY_CODE")
            .env_remove("CARROT_NO_STD_CACHE")
            .env_remove("CARROT_STD_CACHE_DIR");
        command.env("CARROT_HOME", dir.0.join(release).join("home")).envs(variables.iter().cloned());
        let out = command.output().expect("run the packaged compiler");
        let log = text(&out.stderr);
        assert!(out.status.success(), "{log}");
        assert_eq!(run(&exe), "ok\n");
        log.contains("phase library code `std`:")
    };
    // Two releases made from one compiler, in different places and at different times, hold the same files.
    let library_files = |release: &str| -> Vec<(String, Vec<u8>)> {
        let entries = fs::read_dir(dir.0.join(release).join("lib/carrot/libraries")).expect("read the libraries");
        let mut files: Vec<(String, Vec<u8>)> = entries
            .map(|entry| entry.expect("read an entry"))
            .map(|entry| {
                (entry.file_name().to_string_lossy().to_string(), fs::read(entry.path()).expect("read a file"))
            })
            .collect();
        files.sort();
        files
    };
    for release in ["one", "two"] {
        dir.write(&format!("{release}/lib/carrot/compiler"), &identity);
        fs::copy(compiler, dir.0.join(release).join(name)).expect("copy the compiler");
        assert!(carrot(release, &[("CARROT_STD_CACHE_DIR", dir.0.join(release).join("lib/carrot"))]));
    }
    let names = |files: &[(String, Vec<u8>)]| files.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
    let (one, two) = (library_files("one"), library_files("two"));
    assert_eq!(names(&one), names(&two));
    assert!(one == two, "the files of one compiler differ: {:?}", names(&one));

    // An installed release makes nothing again, and leaves the cache alone.
    assert!(!carrot("two", &[]), "the packaged code was not used");
    assert!(!dir.0.join("two/home/cache/std/libraries").exists());
    // Files packaged with another compiler are not this one's.
    dir.write("two/lib/carrot/compiler", "1 other\n");
    assert!(carrot("two", &[]), "another compiler's files were used");
}

/// Official packages for a bundle: `shout` uses `mark`, and `tally` has a constant read from a file and a static.
const OFFICIAL: &[(&str, &str)] = &[
    ("mark/carrot.toml", "[package]\nname = \"mark\"\nversion = \"0.1.0\"\nedition = \"2027\"\n"),
    ("mark/src/mark.ct", "fn bang(): i32 {\n    33\n}\n"),
    ("shout/carrot.toml", "[package]\nname = \"shout\"\nversion = \"0.1.0\"\nedition = \"2027\"\n"),
    ("shout/src/shout.ct", "use mark.bang\n\nfn loud(): i32 {\n    bang() + 1\n}\n"),
    ("tally/carrot.toml", "[package]\nname = \"tally\"\nversion = \"0.1.0\"\nedition = \"2027\"\n"),
    ("tally/src/count.txt", "40"),
    (
        "tally/src/tally.ct",
        "const START: str = embed(\"count.txt\")\n\nstatic mut TOTAL: i64 = 2\n\nfn add(n: i64): i64 {\n    unsafe {\n        TOTAL += n\n        TOTAL\n    }\n}\n\nfn start(): str {\n    START\n}\n",
    ),
];

#[test]
fn a_packaged_compiler_uses_the_official_packages_it_came_with() {
    let dir = TempDir::new("bundled");
    dir.write("uses_all.ct", "use mark\nuse shout\nuse tally\n\nfn main() {\n    println(\"all\")\n}\n");
    dir.write("uses_mark.ct", "use mark\n\nfn main() {\n    println(\"{mark.bang()}\")\n}\n");
    dir.write(
        "uses_both.ct",
        "use shout\nuse tally\n\nfn main() {\n    println(\"{shout.loud()} {tally.start()} {tally.add(5)}\")\n}\n",
    );
    let compiler = Path::new(env!("CARGO_BIN_EXE_carrot"));
    let bytes = fs::read(compiler).expect("read the compiler");
    let identity = format!("{} {}\n", bytes.len(), carrot_sha256::hex(&bytes));
    let name = compiler.file_name().expect("a file name");
    // Builds `program` with the compiler of `release` and the packages beside it, and gives the log and the output.
    let carrot = |release: &str, program: &str, variables: &[(&str, PathBuf)]| -> (String, String) {
        let exe = dir.0.join(if cfg!(windows) { "main.exe" } else { "main" });
        let mut command = Command::new(dir.0.join(release).join(name));
        command.args(["build", "-v", program, "-o"]).arg(&exe).current_dir(&dir.0);
        command
            .env_remove("CARROT_NO_LIBRARY_CODE")
            .env_remove("CARROT_NO_STD_CACHE")
            .env_remove("CARROT_STD_CACHE_DIR")
            .env_remove("CARROT_PACKAGES")
            .env_remove("CARROT_MAKE_BUNDLE");
        command.env("CARROT_HOME", dir.0.join(release).join("home")).envs(variables.iter().cloned());
        let out = command.output().expect("run the packaged compiler");
        let log = text(&out.stderr);
        assert!(out.status.success(), "{log}");
        (log.clone(), run(&exe))
    };
    let library_files = |release: &str| -> Vec<(String, Vec<u8>)> {
        let entries = fs::read_dir(dir.0.join(release).join("lib/carrot/libraries")).expect("read the libraries");
        let mut files: Vec<(String, Vec<u8>)> = entries
            .map(|entry| entry.expect("read an entry"))
            .map(|entry| {
                (entry.file_name().to_string_lossy().to_string(), fs::read(entry.path()).expect("read a file"))
            })
            .collect();
        files.sort();
        files
    };
    // Two releases in different places make the same bundle: the files of the packages, beside the compiler as in a
    // release archive, have portable names.
    for release in ["one", "two"] {
        for (path, source) in OFFICIAL {
            dir.write(&format!("{release}/packages/{path}"), source);
        }
        dir.write(&format!("{release}/lib/carrot/compiler"), &identity);
        fs::copy(compiler, dir.0.join(release).join(name)).expect("copy the compiler");
        let variables = [
            ("CARROT_STD_CACHE_DIR", dir.0.join(release).join("lib/carrot")),
            ("CARROT_MAKE_BUNDLE", PathBuf::from("1")),
        ];
        let (log, printed) = carrot(release, "uses_all.ct", &variables);
        assert_eq!(printed, "all\n");
        for package in ["mark", "shout", "tally"] {
            assert!(log.contains(&format!("phase library code `{package}`:")), "{package} was not compiled: {log}");
        }
    }
    let names = |files: &[(String, Vec<u8>)]| files.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>();
    let (one, two) = (library_files("one"), library_files("two"));
    assert_eq!(names(&one), names(&two));
    assert!(one == two, "the bundles of one compiler differ: {:?}", names(&one));
    assert_eq!(names(&one).iter().filter(|name| name.ends_with(".bundle")).count(), 1, "{:?}", names(&one));
    // Only the last library of the bundle keeps the checked state; the others keep their packages.
    let ctlib = |package: &str| {
        one.iter().find(|(name, _)| name.starts_with(&format!("{package}-")) && name.ends_with(".ctlib"))
    };
    let (mark, tally) = (ctlib("mark").expect("mark's library"), ctlib("tally").expect("tally's library"));
    assert!(mark.1.len() < tally.1.len() / 4, "mark keeps a state: {} and {} bytes", mark.1.len(), tally.1.len());

    // An installed release checks and compiles none of them, whichever it uses, and leaves the cache alone.
    let (log, printed) = carrot("two", "uses_mark.ct", &[]);
    assert_eq!(printed, "33\n");
    assert!(!log.contains("phase library code"), "{log}");
    let (log, printed) = carrot("two", "uses_both.ct", &[]);
    assert_eq!(printed, "34 40 7\n");
    assert!(!log.contains("phase library code"), "{log}");
    assert!(!dir.0.join("two/home/cache/std/libraries").exists(), "the cache was written");
    // An edited package is not the bundled one: it is checked and compiled again.
    dir.write("two/packages/mark/src/mark.ct", "fn bang(): i32 {\n    32\n}\n");
    let (log, printed) = carrot("two", "uses_mark.ct", &[]);
    assert_eq!(printed, "32\n");
    assert!(log.contains("phase library code `mark`:"), "{log}");
}

#[test]
fn parallel_library_and_program_builds_match_single_job() {
    let dir = TempDir::new("parallel-match");
    for (path, source) in OFFICIAL {
        dir.write(&format!("packages/{path}"), source);
    }
    dir.write(
        "main.ct",
        "use mark\nuse shout\nuse tally\n\nfn main() {\n    println(\"{mark.bang()} {shout.loud()} {tally.start()} {tally.add(5)}\")\n}\n",
    );
    let build = |name: &str, jobs: &str| -> (String, Vec<(String, Vec<u8>)>) {
        let cache = dir.0.join(format!("cache-{name}"));
        let exe = dir.0.join(if cfg!(windows) { format!("{name}.exe") } else { name.to_string() });
        let mut command = Command::new(env!("CARGO_BIN_EXE_carrot"));
        command.args(["build", "-v", "-j", jobs, "main.ct", "-o"]).arg(&exe).current_dir(&dir.0);
        command
            .env_remove("CARROT_NO_LIBRARY_CODE")
            .env_remove("CARROT_NO_STD_CACHE")
            .env_remove("CARROT_MAKE_BUNDLE")
            .env("CARROT_STD_CACHE_DIR", &cache)
            .env("CARROT_PACKAGES", dir.0.join("packages"));
        let out = command.output().expect("run carrot");
        let log = text(&out.stderr);
        assert!(out.status.success(), "{log}");
        assert_eq!(run(&exe), "33 34 40 7\n");
        let ext = if cfg!(windows) { ".lib" } else { ".a" };
        let mut files: Vec<(String, Vec<u8>)> = fs::read_dir(cache.join("libraries"))
            .expect("read libraries cache")
            .map(|e| e.expect("entry"))
            .filter(|e| {
                let n = e.file_name().to_string_lossy().to_string();
                n.ends_with(".code") || n.ends_with(ext)
            })
            .map(|e| (e.file_name().to_string_lossy().to_string(), fs::read(e.path()).expect("read file")))
            .collect();
        files.sort();
        (log, files)
    };
    let (seq_log, seq_files) = build("seq", "1");
    let (par_log, par_files) = build("par", "4");
    assert!(!seq_files.is_empty(), "no library archives were written: {seq_log}");
    let seq_names: Vec<&str> = seq_files.iter().map(|(n, _)| n.as_str()).collect();
    let par_names: Vec<&str> = par_files.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(par_names, seq_names, "archive/manifest filenames differ\nseq:\n{seq_log}\npar:\n{par_log}");
    for ((name, par_bytes), (_, seq_bytes)) in par_files.iter().zip(&seq_files) {
        assert_eq!(par_bytes, seq_bytes, "library cache file `{name}` differs between -j 4 and -j 1");
    }
}

/// Only a loaded official package gets its compiler-supplied object. An ordinary dependency called `gpu` cannot
/// opt into it by name. Even a relocated official directory supplies no native code: the invalid C here must
/// never be compiled by the installed driver.
#[test]
fn native_objects_belong_to_resolved_official_packages() {
    let dir = TempDir::new("official-native");
    let manifest = "[package]\nname = \"gpu\"\nversion = \"0.1.0\"\nedition = \"2027\"\n";
    for root in ["official", "other"] {
        dir.write(&format!("{root}/gpu/carrot.toml"), manifest);
        dir.write(&format!("{root}/gpu/src/gpu.ct"), "fn answer(): i32 {\n    42\n}\n");
        dir.write(&format!("{root}/gpu/native/carrot_gpu.c"), "#error not part of this compiler\n");
    }
    let app = "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2027\"\n[lib]\nkind = \"static\"\n";
    dir.write("probe/src/lib.ct", "use gpu\n\nextern \"C\" fn probe(): i32 {\n    gpu.answer()\n}\n");
    let archive = dir.0.join(if cfg!(windows) { "probe.lib" } else { "probe.a" });
    for official in [true, false] {
        let dep = if official { "" } else { "[dependencies]\ngpu = { path = \"../other/gpu\" }\n" };
        dir.write("probe/carrot.toml", &format!("{app}{dep}"));
        let out = Command::new(env!("CARGO_BIN_EXE_carrot"))
            .args(["build", "probe", "-o"])
            .arg(&archive)
            .current_dir(&dir.0)
            .env("CARROT_HOME", dir.0.join("home"))
            .env("CARROT_PACKAGES", dir.0.join("official"))
            .output()
            .expect("build a static library");
        assert!(out.status.success(), "{}", text(&out.stderr));
        let bytes = fs::read(&archive).expect("a static archive");
        // ar and lib.exe both record the object member's name verbatim.
        let includes = |name: &str| {
            let member = format!("carrot_{name}.{}", if cfg!(windows) { "obj" } else { "o" });
            bytes.windows(member.len()).any(|window| window == member.as_bytes())
        };
        assert_eq!(includes("gpu"), official);
        assert!(!includes("fonts") && !includes("radish"));
    }
}

/// The test target can be a checkout or a source-test copy, neither matching the installed packages directory.
/// Its wrapper must retain that exact entry's bundled bridge, with no display, font, or GPU provider required.
#[test]
fn native_doc_tests_keep_the_tested_entry_identity() {
    let dir = TempDir::new("native-doc-entry");
    let fixtures = [
        ("fonts", "carrot_fonts_close(handle: CPtr<CVoid>)", "carrot_fonts_close(CPtr.null())"),
        ("gpu", "cgp_release(handle: CPtr<CVoid>)", "cgp_release(CPtr.null())"),
        ("radish", "carrot_ui_close(id: u32)", "carrot_ui_close(0)"),
        // The extra link input must not change ordinary packages' doc or unit tests.
        ("plain", "", ""),
    ];
    for (name, signature, call) in fixtures {
        let manifest = format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2027\"\n\
             [target.linux.link]\nlibs = [\"dl\"]\n"
        );
        // Radish's shim calls the window package's, so its libraries are those of both manifests.
        let manifest = if name == "radish" {
            format!(
                "{manifest}[target.windows.link]\n\
                 libs = [\"user32\", \"gdi32\", \"shell32\", \"imm32\", \"ole32\", \"uuid\"]\n"
            )
        } else {
            manifest
        };
        let native = if signature.is_empty() {
            String::new()
        } else {
            format!("extern \"C\" {{\n    priv fn {signature}\n}}\n")
        };
        let probe = if call.is_empty() { String::new() } else { format!("    unsafe {{ {call} }}\n") };
        let source = format!(
            "//! ```\n//! use {name}.probe\n//! probe()\n//! ```\n\n\
             {native}\nfn probe() {{\n{probe}}}\n\n\
             test \"unit native bridge\" {{\n    probe()\n}}\n"
        );
        let original = format!("checkout/packages/{name}");
        let copied = format!("source-test-copy/{name}");
        dir.write(&format!("{original}/carrot.toml"), &manifest);
        dir.write(&format!("{original}/src/{name}.ct"), &source);
        for path in ["carrot.toml".to_string(), format!("src/{name}.ct")] {
            let dest = dir.0.join(&copied).join(&path);
            fs::create_dir_all(dest.parent().expect("a parent")).expect("create copied package");
            fs::copy(dir.0.join(&original).join(&path), dest).expect("copy the test target");
        }
        for target in [&original, &copied] {
            for release in [false, true] {
                for doc_only in [false, true] {
                    let mut command = Command::new(env!("CARGO_BIN_EXE_carrot"));
                    command.arg("test").arg(target).args(["-j", "1"]);
                    if release {
                        command.arg("--release");
                    }
                    if doc_only {
                        command.arg("--doc");
                    }
                    let out = command
                        .current_dir(&dir.0)
                        .env("CARROT_HOME", dir.0.join("home"))
                        .env_remove("CARROT_PACKAGES")
                        .env_remove("CARROT_MAKE_BUNDLE")
                        .env_remove("CARROT_NO_LIBRARY_CODE")
                        .env_remove("CARROT_NO_STD_CACHE")
                        .env_remove("CARROT_STD_CACHE_DIR")
                        .output()
                        .expect("run native package tests with installed-style package lookup");
                    let log = format!("{}\n{}", text(&out.stdout), text(&out.stderr));
                    assert!(out.status.success(), "{target}, release={release}, doc={doc_only}:\n{log}");
                    let expected = if doc_only { "1 passed" } else { "2 passed" };
                    assert!(log.contains(expected) && log.contains("0 failed"), "{log}");
                }
            }
        }
    }
}

#[test]
fn release_reports_archive_imports_and_runs_the_linked_program() {
    let dir = workspace("direct-imports");
    let exe = dir.0.join(if cfg!(windows) { "direct.exe" } else { "direct" });
    let output = exe.to_str().expect("a UTF-8 path");
    // Emitting IR tells the driver to bypass library archives. Use a normal linked build to test this path.
    let result = dir.carrot(&["build", "--release", "-v", "app", "-o", output], false);
    let log = text(&result.stderr);
    assert!(result.status.success(), "{log}");
    assert!(log.contains("phase library code `middle`:"), "{log}");
    let copies = log.lines().find_map(|line| line.trim().strip_prefix("library inliner copies: "));
    assert!(copies.and_then(|n| n.parse::<usize>().ok()).is_some_and(|n| n > 0), "{log}");
    assert_eq!(run(&exe), "25 2\n");
}

#[test]
fn shared_codegen_timings_reports_archive_and_program_workers() {
    for workers in ["1", "6"] {
        let dir = workspace(&format!("worker-timings-{workers}"));
        let exe = dir.0.join(if cfg!(windows) { "timed.exe" } else { "timed" });
        let report = dir.0.join("timed.json");
        let out = dir.carrot(
            &[
                "build",
                "--release",
                "-v",
                "-j",
                workers,
                "app",
                "-o",
                exe.to_str().unwrap(),
                "--timings-out",
                report.to_str().unwrap(),
            ],
            false,
        );
        let log = text(&out.stderr);
        assert!(out.status.success(), "{log}");
        assert_eq!(run(&exe), "25 2\n");
        let json = fs::read_to_string(report).expect("read timings");
        for field in [
            "\"codegen_batches\":[{\"index\":1,\"worker_spans\":[",
            "\"job\":\"middle\",\"job_kind\":\"archive\"",
            "\"job_kind\":\"program\"",
            "\"queue_ms\":",
            "\"worker_ms\":",
        ] {
            assert!(json.contains(field), "missing {field}:\n{json}");
        }
        if workers == "1" {
            assert!(json.contains("\"worker\":1,"), "{json}");
            assert!(!json.contains("\"worker\":2,"), "{json}");
        }
    }
}

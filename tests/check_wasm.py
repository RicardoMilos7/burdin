#!/usr/bin/env python3
"""WASI preview 1 compiler conformance (issue #836, spec/wasm.md).

Use --native-only to audit the reference fixtures with no Wasmtime or WASI SDK.
A full run never falls back to native when the WASI toolchain is missing.
"""

import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tests" / "wasm"
WASI_TARGET = ("--target", "wasm32-wasi")
TEST_SUMMARY = re.compile(rb"^test result: (\d+) passed, (\d+) failed.*$", re.MULTILINE)
MARKER = re.compile(r"//~ (E\d{4})")
WASM_V1 = b"\x00asm\x01\x00\x00\x00"

# Deliberately select platform-independent cases; do not silently skip a case
# based on the compiler result. In particular m11's LLVM-C host test is not a
# WASI test. Some milestones' successes live in their extracted unit projects.
PROGRAMS = (
    "m01_hello/hello.ct",
    "m01_hello/hello_strings.ct",
    "m02_basics/hex_unicode_escapes.ct",
    "m08_modules/multi_file/src/main.ct",
    "m09_stdlib/env_args.ct",
    "m09_stdlib/exit_code.ct",
    "m14_format/format_positional.ct",
    "m16_errors/main_result_ok.ct",
    "m17_arguments/default_values.ct",
    "m17_arguments/named_arguments.ct",
    "m18_extension/aliased_import/src/main.ct",
    "m19_operators/arith_ops.ct",
    "m19_operators/index_closure.ct",
    "m20_const/const_values.ct",
    "m20_const/static_values.ct",
    "m21_reflect/annotations.ct",
    "m21_reflect/reflect_construct.ct",
    "m22_build/generated_module/src/main.ct",
    "m24_stdlib/io_stdin_read_bytes.ct",
    "m24_stdlib/io_stdout_write_bytes.ct",
    "m24_stdlib/io_stderr_write_bytes.ct",
)

# A focused selection from each unit project keeps CI runtime bounded. Use a
# named filter when testing every case in a module could include host services.
UNIT_TESTS = (
    ("m04_data/unit", "stack machine over an array of enum values", 1),
    ("m05_ownership/unit", "locals drop in reverse order", 1),
    ("m06_conventions/unit", "a mut integer parameter", 1),
    ("m07_generics/unit", "recursive types through List", 1),
    ("m10_test_runner/all_pass.ct", "", 3),
    ("m12_closures/unit", "a zero-argument closure may return unit", 1),
    ("m13_iterators/unit", "iter yields borrowed pairs", 1),
    ("m15_any/unit", "match on a box takes the value out by type", 1),
    ("m18_extension/unit", "an extension on a generic struct", 1),
    ("m23_allocators/unit", "a List<u128> asks for 16-byte alignment", 1),
    ("wasm/atomic_pointer.ct", "", 2),
    ("wasm/test_isolation.ct", "", 2),
)

REFUSALS = ("channel", "dylib", "memory_map", "native_c", "process", "pty", "socket", "task", "thread")


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def executable(value):
    resolved = shutil.which(os.fspath(value))
    require(resolved is not None, f"executable not found: {value}")
    return Path(resolved).resolve()


def run(argv, *, cwd, env, stdin=b""):
    argv = [os.fspath(arg) for arg in argv]
    try:
        return subprocess.run(argv, cwd=cwd, env=env, input=stdin, capture_output=True, timeout=180, check=False)
    except (OSError, subprocess.TimeoutExpired) as error:
        raise RuntimeError(f"{shlex.join(argv)}: {error}") from error


def describe(result):
    return (
        f"{shlex.join(result.args)}\n"
        f"exit {result.returncode}\nstdout: {result.stdout!r}\nstderr: {result.stderr!r}"
    )


def success(result):
    require(result.returncode == 0, describe(result))


def compare(label, actual, expected):
    got = (actual.returncode, actual.stdout, actual.stderr)
    require(got == expected, f"{label}: expected (exit, stdout, stderr) {expected!r}\n{describe(actual)}")


@dataclass(frozen=True)
class Case:
    source: Path
    target: Path
    args: tuple[str, ...] = ()
    stdin: bytes = b""
    expected: tuple[int, bytes, bytes] = (0, b"", b"")
    mounts: bool = False
    env_vars: tuple[str, ...] = ()


def parity_case(relative):
    source = ROOT / "tests" / relative
    args, stdin, stdout, stderr = (), bytearray(), bytearray(), bytearray()
    exit_code, seen_run = 0, False
    for line in source.read_text(encoding="utf-8").splitlines():
        if line.startswith("//> "):
            stdout.extend((line[4:] + "\n").encode())
        elif line == "//@ run":
            seen_run = True
        elif line.startswith("//@ args: "):
            args = tuple(shlex.split(line.removeprefix("//@ args: ")))
        elif line.startswith("//@ stdin: "):
            stdin.extend((line.removeprefix("//@ stdin: ") + "\n").encode())
        elif line.startswith("//@ stdin-eof: "):
            stdin.extend(line.removeprefix("//@ stdin-eof: ").encode())
        elif line.startswith("//@ stderr: "):
            stderr.extend((line.removeprefix("//@ stderr: ") + "\n").encode())
        elif line.startswith("//@ exit-code: "):
            exit_code = int(line.removeprefix("//@ exit-code: "))
        elif line.startswith("//@ ") and not line.startswith("//@ keep-run:"):
            raise RuntimeError(f"{source}: unsupported parity directive {line}")
    require(seen_run, f"{source}: not a run fixture")
    # Multi-file projects (including m22's build.ct) must take the package path.
    target = source.parent.parent if (source.parent.parent / "carrot.toml").is_file() else source
    return Case(source, target, args, bytes(stdin), (exit_code, bytes(stdout), bytes(stderr)))


def wasi_case(filename, stdout, *, mounts=False, env_vars=()):
    source = FIXTURES / filename
    return Case(source, source, expected=(0, stdout, b""), mounts=mounts, env_vars=env_vars)


def build(carrot, case, profile, artifact, target, cwd, env):
    start = time.monotonic()
    result = run([carrot, "build", "--offline", *profile, *target, case.target, "-o", artifact], cwd=cwd, env=env)
    success(result)
    require(artifact.is_file(), f"compiler did not emit {artifact}")
    return time.monotonic() - start


def verify_command_module(artifact):
    """Check Carrot's ABI surface; Wasmtime validates the rest on instantiation."""
    module = artifact.read_bytes()
    require(module.startswith(WASM_V1), f"{artifact}: not a WebAssembly core module v1")

    def get_u32(data, pos):
        value = 0
        for shift in range(0, 35, 7):
            require(pos < len(data), f"{artifact}: truncated section")
            byte = data[pos]
            pos += 1
            value |= (byte & 0x7f) << shift
            if byte < 0x80:
                require(value <= 0xffffffff, f"{artifact}: invalid section offset")
                return value, pos
        raise RuntimeError(f"{artifact}: invalid section offset")

    def get_name(data, pos):
        length, start = get_u32(data, pos)
        end = start + length
        require(end <= len(data), f"{artifact}: truncated import/export name")
        return data[start:end], end

    exports = {}
    pos = len(WASM_V1)
    while pos < len(module):
        kind = module[pos]
        size, start = get_u32(module, pos + 1)
        pos = start + size
        require(pos <= len(module), f"{artifact}: section exceeds file size")
        if kind not in (2, 7):
            continue
        data = module[start:pos]
        count, cursor = get_u32(data, 0)
        for _ in range(count):
            if kind == 2:
                namespace, cursor = get_name(data, cursor)
                require(namespace == b"wasi_snapshot_preview1", f"{artifact}: unexpected import module {namespace!r}")
            name, cursor = get_name(data, cursor)
            require(cursor < len(data), f"{artifact}: missing import/export kind")
            item_kind = data[cursor]
            if kind == 2:
                require(item_kind == 0, f"{artifact}: unexpected non-function import {name!r}")
            else:
                exports[name] = item_kind
            _, cursor = get_u32(data, cursor + 1)
        require(cursor == len(data), f"{artifact}: trailing import/export data")
    require(exports.get(b"_start") == 0 and exports.get(b"memory") == 2,
            f"{artifact}: missing WASI command function or exported memory")


def run_wasm(wasmtime, artifact, case, cwd, env):
    verify_command_module(artifact)
    options = [f"--dir={cwd}::."] if case.mounts else []
    options.extend(f"--env={name}" for name in case.env_vars)
    # Wasmtime validates a module before instantiation and requires WASI's
    # command entry point. Empty or malformed modules cannot pass stdout parity.
    return run([wasmtime, "run", *options, "--", artifact, *case.args], cwd=cwd, env=env, stdin=case.stdin)


def assert_marked_refusal(carrot, source, cwd, env, *, project=None, target=WASI_TARGET):
    expected = {(int(i), code) for i, line in enumerate(source.read_text(encoding="utf-8").splitlines(), 1)
                for code in MARKER.findall(line)}
    require(expected, f"{source}: no //~ error markers")
    for command in ("check", "build"):
        output = cwd / "unexpected.wasm"
        options = ["-o", output] if command == "build" else []
        result = run([carrot, command, "--offline", "--diagnostic-format", "json", *target, project or source, *options],
                     cwd=cwd, env=env)
        require(result.returncode > 0 and not output.exists(), f"{source}: expected pre-link refusal\n{describe(result)}")
        found = set()
        for line in (result.stdout + b"\n" + result.stderr).splitlines():
            if not line.startswith(b"{"):
                continue
            entry = json.loads(line)
            if entry.get("type") == "diagnostic" and entry.get("severity") == "error":
                spans = [entry.get("span") or {}]
                if project:
                    # Build failures may anchor at main.ct and point to a
                    # related manifest location for the rejected table.
                    spans.extend(item.get("span") or {} for item in entry.get("related", ()))
                marked_locations = [span for span in spans
                                    if span.get("file") and (cwd / span["file"]).resolve() == source]
                require(marked_locations, f"non-fixture diagnostic\n{describe(result)}")
                found.update((span["line"], entry["code"]) for span in marked_locations)
        require(found == expected, f"{source}: expected markers {expected}, found {found}\n{describe(result)}")



def manifest_refusal(carrot, cwd, env):
    project = cwd / "native-link"
    (project / "src").mkdir(parents=True)
    (project / "src/main.ct").write_text("fn main() {}\n", encoding="utf-8")
    manifest = project / "carrot.toml"
    manifest.write_text(
        '[package]\nname = "native_link"\nversion = "0.1.0"\n'
        '[link] # //~ E0314\nlibs = ["not-a-wasi-library"]\n',
        encoding="utf-8",
    )
    assert_marked_refusal(carrot, manifest, cwd, env, project=project)


def tests_summary(carrot, path, selection, count, profile, target, cwd, env):
    args = ["--filter", selection] if selection else []
    result = run([carrot, "test", "--offline", "-j", "1", *profile, *target, *args, path], cwd=cwd, env=env)
    success(result)
    summary = TEST_SUMMARY.search(result.stdout)
    require(summary and tuple(map(int, summary.groups())) == (count, 0), describe(result))




def allocator_leak(carrot, profile, target, cwd, env):
    path = ROOT / "tests/runner/leaks"
    result = run([carrot, "test", "--offline", "-j", "1", *profile, *target, path], cwd=cwd, env=env)
    summary = TEST_SUMMARY.search(result.stdout)
    require(result.returncode == 1 and summary and tuple(map(int, summary.groups())) == (1, 1) and
            b"1 allocation(s) leaked, 16 byte(s)" in result.stdout + result.stderr,
            f"checking allocator did not report the expected leak\n{describe(result)}")



def cli_refusals(carrot, cwd, env):
    hello = ROOT / "tests/m01_hello/hello.ct"
    tests = ROOT / "tests/m10_test_runner/all_pass.ct"
    cases = (
        ("build", hello, ("--sanitize", "address"), b"`--target` cannot be combined"),
        ("build", hello, ("--pgo-generate",), b"profile-guided optimization"),
        ("build", hello, ("--link-lib", "not-a-wasi-library"), b"`--link-lib` is not supported"),
        ("build", hello, ("--backend", "cranelift"), b"`--backend cranelift` is not supported"),
        ("run", hello, ("--jit",), b"`--jit` is not supported"),
        ("run", hello, ("--profile-alloc",), b"`--profile-alloc` is not supported"),
        ("test", tests, ("--interpret",), b"`--interpret` is not supported"),
        ("test", tests, ("--mutate",), b"`--mutate` is not supported"),
        ("test", tests, ("--fuzz-replay",), b"`--fuzz-replay` is not supported"),
        ("debug", hello, (), b"unknown argument `--target`"),
        ("fuzz", hello, (), b"`--target`"),
    )
    for command, path, extra_args, diagnostic in cases:
        result = run([carrot, command, path, *WASI_TARGET, *extra_args], cwd=cwd, env=env)
        require(result.returncode == 2 and diagnostic in result.stderr, f"expected usage diagnostic\n{describe(result)}")
    output = cwd / "never-created"
    invalid_env = dict(env, CARROT_WASI_RUNNER=os.fspath(output))
    result = run([carrot, "run", "--offline", *WASI_TARGET, hello], cwd=cwd, env=invalid_env)
    require(result.returncode != 0 and not result.stdout and os.fsencode(output) in result.stderr,
            f"missing runner must not fall back to executing a host artifact\n{describe(result)}")
    return len(cases) + 1



def toolchain_boundaries(carrot, wasmtime, cwd, env):
    alias = ("--target", "wasm32-wasip1")
    missing = cwd / "not-installed"
    frontend_env = dict(env, CARROT_CC_WASM32_WASI=os.fspath(missing),
                        CARROT_SYSROOT_WASM32_WASI=os.fspath(missing), CARROT_WASI_RUNNER=os.fspath(missing))
    target_facts = FIXTURES / "target_facts.ct"
    success(run([carrot, "check", "--offline", *alias, target_facts], cwd=cwd, env=frontend_env))
    # A build may use the SDK but must not need a configured WASI runner.
    build_env = dict(env, CARROT_WASI_RUNNER=os.fspath(missing))
    source = cwd / "default-output.ct"
    shutil.copyfile(ROOT / "tests/m01_hello/hello.ct", source)
    success(run([carrot, "build", "--offline", *alias, "--emit", "obj", source], cwd=cwd, env=build_env))
    artifact = cwd / "default-output.wasm"
    obj = cwd / "default-output.o"
    require(artifact.is_file() and obj.is_file(), "default WASI module or requested object was not emitted")
    with obj.open("rb") as stream:
        require(stream.read(len(WASM_V1)) == WASM_V1, "WASI object is not a wasm32 object")
    compare("command built via wasm32-wasip1 alias", run_wasm(wasmtime, artifact, parity_case("m01_hello/hello.ct"),
                                                                cwd, env), (0, b"Hello, Carrot!\n", b""))


def traps(carrot, wasmtime, label, profile, native_dir, guest_dir, env):
    for relative, expected_stdout, diagnostic in (
        ("m02_basics/panic_flushes_stdout.ct", b"flushed line\n", b"boom"),
        ("m16_errors/main_result_err.ct", b"before\n", b"loading settings: cannot read cfg.toml: not found"),
    ):
        source = ROOT / "tests" / relative
        case = Case(source, source)
        native = native_dir / source.stem
        build(carrot, case, profile, native, (), native_dir, env)
        native_result = run([native], cwd=native_dir, env=env)
        require(native_result.returncode != 0 and native_result.stdout == expected_stdout and
                diagnostic in native_result.stderr, f"native/{label} failure path\n{describe(native_result)}")
        if wasmtime:
            artifact = guest_dir / f"{source.stem}.wasm"
            build(carrot, case, profile, artifact, WASI_TARGET, guest_dir, env)
            result = run_wasm(wasmtime, artifact, case, guest_dir, env)
            require(result.returncode > 0 and result.stdout == expected_stdout and diagnostic in result.stderr,
                    f"wasi/{label} failure path\n{describe(result)}")


def profile_matrix(carrot, wasmtime, label, profile, cwd, env):
    build_seconds, sizes = [], []
    cases = [parity_case(relative) for relative in PROGRAMS]
    cases += [wasi_case("clock_and_random.ct", b"clock and entropy\n"),
              wasi_case("env.ct", b"environment\n", env_vars=("CARROT_WASM_TEST_VALUE",)),
              wasi_case("preopened_files.ct", b"files\n", mounts=True),
              wasi_case("atomic_pointer.ct", b"pointer atomics\n")]
    native_dir, guest_dir = cwd / "native", cwd / "guest"
    native_dir.mkdir()
    guest_dir.mkdir()
    for i, case in enumerate(cases):
        native = native_dir / f"case-{i}"
        build(carrot, case, profile, native, (), native_dir, env)
        compare(f"native/{label} {case.source.name}",
                run([native, *case.args], cwd=native_dir, env=env, stdin=case.stdin), case.expected)
        if wasmtime:
            artifact = guest_dir / f"case-{i}.wasm"
            build_seconds.append(build(carrot, case, profile, artifact, WASI_TARGET, guest_dir, env))
            sizes.append(artifact.stat().st_size)
            compare(f"wasi/{label} {case.source.name}",
                    run_wasm(wasmtime, artifact, case, guest_dir, env), case.expected)
    expected_bytes = bytes([0, 255, 13, 10])
    require((native_dir / "nested/final.bin").read_bytes() == expected_bytes, "native file round trip changed its bytes")
    if wasmtime:
        require((guest_dir / "nested/final.bin").read_bytes() == expected_bytes, "WASI file round trip changed its bytes")

    traps(carrot, wasmtime, label, profile, native_dir, guest_dir, env)

    for relative, selection, count in UNIT_TESTS:
        path = ROOT / "tests" / relative
        tests_summary(carrot, path, selection, count, profile, (), native_dir, env)
        if wasmtime:
            tests_summary(carrot, path, selection, count, profile, WASI_TARGET, guest_dir, env)
    allocator_leak(carrot, profile, (), native_dir, env)
    if wasmtime:
        allocator_leak(carrot, profile, WASI_TARGET, guest_dir, env)
        for i, case in enumerate((wasi_case("target_facts.ct", b"32-bit WASI\n"),
                                  wasi_case("no_preopen.ct", b"no implicit preopen\n"),
                                  wasi_case("dead_native_branch.ct", b"native branch omitted\n"))):
            artifact = guest_dir / f"wasi-only-{i}.wasm"
            (guest_dir / "secret.txt").write_text("only on the host\n", encoding="utf-8")
            build(carrot, case, profile, artifact, WASI_TARGET, guest_dir, env)
            compare(f"wasi/{label} {case.source.name}", run_wasm(wasmtime, artifact, case, guest_dir, env), case.expected)
            require(not (guest_dir / "should-not-exist").exists(), "guest wrote outside its capability set")

        for relative in ("m09_stdlib/env_args.ct", "m09_stdlib/exit_code.ct", "m24_stdlib/io_stdin_read_bytes.ct"):
            case = parity_case(relative)
            result = run([carrot, "run", "--offline", *profile, *WASI_TARGET, case.target, "--", *case.args],
                         cwd=guest_dir, env=env, stdin=case.stdin)
            compare(f"carrot run/{label} {case.source.name}", result, case.expected)
        env_case = wasi_case("runner_env.ct", b"explicit guest environment\n")
        env_result = run([carrot, "run", "--offline", *profile, *WASI_TARGET, env_case.target], cwd=guest_dir,
                         env=dict(env, CARROT_WASI_ENV="CARROT_WASM_TEST_VALUE",
                                  CARROT_WASM_TEST_AMBIENT="only on the host"))
        compare(f"carrot run/{label} explicit environment forwarding", env_result, env_case.expected)
        print(f"{label}: {len(cases)} native/WASI program pairs, {len(UNIT_TESTS)} unit selections, "
              f"3 WASI capability/target cases, 2 error paths, 1 allocator leak, 4 CLI runs; median WASI build "
              f"{statistics.median(build_seconds):.2f}s, median module {statistics.median(sizes):.0f} bytes")
    else:
        print(f"{label}: {len(cases)} native reference programs and {len(UNIT_TESTS)} unit selections passed")


def main():
    if os.name == "posix":
        import resource
        _, hard_limit = resource.getrlimit(resource.RLIMIT_CORE)
        resource.setrlimit(resource.RLIMIT_CORE, (0, hard_limit))
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--carrot", default=os.environ.get("CARROT", ROOT / "target/ci/carrot"))
    parser.add_argument("--wasmtime", default=os.environ.get("CARROT_WASI_RUNNER", "wasmtime"))
    parser.add_argument("--native-only", action="store_true", help="audit the native reference fixtures only")
    parser.add_argument("--profile", choices=("debug", "release"), action="append", help="default: both")
    args = parser.parse_args()
    carrot = executable(args.carrot)
    wasmtime = None if args.native_only else executable(args.wasmtime)
    env = dict(os.environ, CARROT_JOBS=os.environ.get("CARROT_JOBS", "2"), NO_COLOR="1",
               CARROT_PACKAGES=os.environ.get("CARROT_PACKAGES", os.fspath(ROOT / "packages")),
               CARROT_WASM_TEST_VALUE="two words 🌱")
    env.pop("CARROT_WASM_TEST_MISSING", None)
    if wasmtime:
        env["CARROT_WASI_RUNNER"] = os.fspath(wasmtime)
    with tempfile.TemporaryDirectory(prefix="carrot-wasi-") as temp:
        cwd = Path(temp).resolve()
        env["CARROT_TARGET_DIR"] = os.fspath(cwd / "target")
        env["CARROT_HOME"] = os.fspath(cwd / "carrot-home")
        for label in args.profile or ("debug", "release"):
            work = cwd / label
            work.mkdir()
            profile_matrix(carrot, wasmtime, label, ("--release",) if label == "release" else (), work, env)
        if wasmtime:
            toolchain_boundaries(carrot, wasmtime, cwd, env)
            n = cli_refusals(carrot, cwd, env)
            print(f"{n} unsupported CLI combinations and runner configuration errors checked")
            refusals = sorted((FIXTURES / "refusals").glob("*.ct"))
            missing = set(REFUSALS) - {source.stem for source in refusals}
            require(not missing, f"missing WASI refusal fixtures: {sorted(missing)}")
            for source in refusals:
                assert_marked_refusal(carrot, source, cwd, env)
            assert_marked_refusal(carrot, ROOT / "tests/m03_typecheck/assign_immutable.ct", cwd, env)
            manifest_refusal(carrot, cwd, env)
            print(f"{len(refusals)} WASI refusal fixtures plus native manifest linkage and a shared frontend error checked in build and check")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except RuntimeError as error:
        print(error, file=sys.stderr)
        sys.exit(1)

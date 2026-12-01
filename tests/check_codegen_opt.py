#!/usr/bin/env python3
"""Checks the code-generation optimizations and the behavior they preserve:
  * drop-flag elimination (issue #427): a local proved moved at every drop site gets no `i1` flag, while a
    conditionally moved local keeps one;
  * bounds-check elision (issue #428): a loop over `0..xs.len()` and a constant index need no check, while an
    out-of-range index still panics;
  * glue deduplication (issue #426): two same-shaped types share one drop-glue function;
  * large arrays (issue #1156): 64 KiB arrays build in linear memory and run, as constants (`static`, `const`,
    `embed`: a literal is one constant, not one `insertvalue` per element) and as values that are copied, passed by
    `own`, returned, chosen by `if`, kept in a struct field, and returned through a closure and an `any` method.
    LLVM's instruction selection fails on a whole value of 65536 elements, so such values live in memory.

The checks read the unoptimized `--emit-ir` text, so they do not depend on the optimization pipeline.
Needs a built driver. BURDIN selects it, like tests/run_tests.py.
"""

import subprocess
import sys

import harness

try:
    import resource
except ImportError:  # Windows: the build runs without a memory limit, under the timeout only.
    resource = None

# The address-space limit for the large-array build: far above what it needs (the driver's thread stacks are
# reserved in it), far below the tens of gigabytes the quadratic literal used before issue #1156.
LARGE_ARRAY_ADDRESS_SPACE = 4 << 30
# The peak resident memory the large-array build may use; a 64 KiB array cost gigabytes before issue #1156.
LARGE_ARRAY_PEAK_RSS = 512 << 20

problems = []
checks = 0


def add_problem(message: str) -> None:
    problems.append(message)


burdin = harness.require_burdin()


def expect_count(description: str, path, pattern: str, expected: int) -> None:
    global checks
    checks += 1
    count = harness.count_lines_containing(harness.read_bytes(path), pattern.encode())
    if count != expected:
        add_problem(f"{description}: {count} occurrences of '{pattern}', expected {expected}")


with harness.temporary_dir("burdin-opt-") as work:
    # --- Drop flags (issue #427) --------------------------------------------------
    harness.write_text(
        work / "flags.bd",
        "fn take(s: String): i32 {\n"
        "    s.len() as i32\n"
        "}\n"
        "fn always(): i32 {\n"
        '    let s = String.from("always")\n'
        "    take(s)\n"
        "}\n"
        "fn maybe(c: bool): i32 {\n"
        '    let s = String.from("maybe")\n'
        "    if c { take(s) } else { 0 }\n"
        "}\n"
        "fn main() {\n"
        "    println((always() + maybe(false)).to_string())\n"
        "}\n",
    )
    built = harness.run(
        [burdin, "build", "flags.bd", "--emit-ir", "flags.ll", "-o", "flags"], cwd=work
    )
    if built.returncode == 0:
        # One `moved` flag for maybe's conditional move; the unconditional move in `always` needs none. The
        # other `i1` is the live flag of the `to_string` temporary in `main`, which drops at the end of its
        # statement (DR5); every temporary carries one so a temporary created in only one branch of a `match`
        # is dropped only where it exists.
        # The comma keeps `alloca i128` (the 128-bit runtime routines) from matching the flags' `alloca i1`.
        expect_count("drop-flag elimination", work / "flags.ll", "alloca i1,", 2)
        expect_count("drop-flag elimination (temporary)", work / "flags.ll", "tmp.live = alloca i1", 1)
        checks += 1
        ran = harness.run([harness.executable_in(work, "flags")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        if output != "6":
            add_problem(f"drop-flag elimination changed the output: '{output}', expected '6'")
    else:
        add_problem(f"burdin build flags.bd: {harness.text(built.stderr).rstrip(chr(10))}")

    # --- Bounds-check elision (issue #428) ---------------------------------------
    harness.write_text(
        work / "bounds.bd",
        "fn sum(xs: [i32; 4]): i32 {\n"
        "    let mut total = 0\n"
        "    for i in 0..xs.len() {\n"
        "        total = total + xs[i]\n"
        "    }\n"
        "    total + xs[1]\n"
        "}\n"
        "fn main() {\n"
        "    println(sum([1, 2, 3, 4]).to_string())\n"
        "}\n",
    )
    built = harness.run(
        [burdin, "build", "bounds.bd", "--emit-ir", "bounds.ll", "-o", "bounds"], cwd=work
    )
    if built.returncode == 0:
        expect_count("bounds-check elision (loop and constant index)", work / "bounds.ll", "bounds.fail", 0)
        checks += 1
        ran = harness.run([harness.executable_in(work, "bounds")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        if output != "12":
            add_problem(f"bounds-check elision changed the output: '{output}', expected '12'")
    else:
        add_problem(f"burdin build bounds.bd: {harness.text(built.stderr).rstrip(chr(10))}")

    harness.write_text(
        work / "oob.bd",
        "fn main() {\n"
        "    let xs = [1, 2, 3]\n"
        "    let i: usize = 5\n"
        "    println(xs[i].to_string())\n"
        "}\n",
    )
    checks += 1
    ran = harness.run([burdin, "run", "oob.bd"], cwd=work)
    if ran.returncode == 0:
        add_problem("out-of-range indexing did not panic")
    elif b"index out of bounds" not in ran.stderr:
        detail = "\n".join(harness.text(ran.stderr).split("\n")[:5])
        add_problem(f"out-of-range indexing did not report a bounds panic: {detail}")

    # --- Glue deduplication (issue #426) ----------------------------------------
    harness.write_text(
        work / "glue.bd",
        "struct A { s: String }\n"
        "struct B { s: String }\n"
        "fn main() {\n"
        '    let a = Heap.new(A { s: String.from("aa") })\n'
        '    let b = Heap.new(B { s: String.from("bb") })\n'
        "    println((*a).s.len().to_string())\n"
        "    println((*b).s.len().to_string())\n"
        "}\n",
    )
    built = harness.run(
        [burdin, "build", "glue.bd", "--emit-ir", "glue.ll", "-o", "glue"], cwd=work
    )
    if built.returncode == 0:
        # `Heap<A>` and `Heap<B>` have the same shape, so their drop glue is generated once.
        expect_count("glue deduplication", work / "glue.ll", "define internal void @burdin.drop", 1)
        checks += 1
        ran = harness.run([harness.executable_in(work, "glue")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        if output != "2\n2":
            add_problem(f"glue deduplication changed the output: '{output}'")
        checks += 1
        try:
            size = harness.file_size(harness.executable_in(work, "glue"))
        except OSError:
            size = "?"
        print(f"glue fixture executable: {size} bytes, 1 shared drop-glue function for 2 types")
    else:
        add_problem(f"burdin build glue.bd: {harness.text(built.stderr).rstrip(chr(10))}")

    # --- Large constant arrays (issue #1156) ---------------------------------------
    harness.write_text(
        work / "large.bd",
        "static mut BUF: [u8; 65536] = [0; 65536]\n"
        'const DATA: [u8; 65536] = embed("data.bin")\n'
        "const SEVENS: [u8; 65536] = [7; 65536]\n"
        "struct Big {\n"
        "    id: u32\n"
        "    data: [u16; 40000]\n"
        "}\n"
        "interface Source {\n"
        "    fn fill(self, v: u8): [u8; 65536]\n"
        "}\n"
        "struct Plain {\n"
        "    base: u8\n"
        "}\n"
        "Plain: Source {\n"
        "    fn fill(self, v: u8): [u8; 65536] {\n"
        "        let mut a: [u8; 65536] = [self.base; 65536]\n"
        "        a[9] = v\n"
        "        a\n"
        "    }\n"
        "}\n"
        "fn total(own a: [u8; 65536]): u64 {\n"
        "    let mut t: u64 = 0\n"
        "    for x in a {\n"
        "        t = t + x as u64\n"
        "    }\n"
        "    t\n"
        "}\n"
        "fn pick(c: bool): [u8; 65536] {\n"
        "    let a: [u8; 65536] = [1; 65536]\n"
        "    let b: [u8; 65536] = [2; 65536]\n"
        "    if c { a } else { b }\n"
        "}\n"
        "fn grow(own b: Big): Big {\n"
        "    let mut c = b\n"
        "    c.id = c.id + 1\n"
        "    c.data[39999] = 77\n"
        "    c\n"
        "}\n"
        "fn make(v: u8): [u8; 65536] {\n"
        "    let mut a: [u8; 65536] = [0; 65536]\n"
        "    a[9] = v\n"
        "    a\n"
        "}\n"
        "fn apply(f: Fn(u8): [u8; 65536], v: u8): [u8; 65536] {\n"
        "    f(v)\n"
        "}\n"
        "fn check_consts() {\n"
        "    let i: usize = 65535\n"
        "    let copy = SEVENS\n"
        "    unsafe {\n"
        "        BUF[i] = 1\n"
        '        println("{BUF[0]} {BUF[i]} {DATA[1]} {DATA[i]} {SEVENS[i]} {copy[3]}")\n'
        "    }\n"
        "}\n"
        "fn check_pick() {\n"
        "    let i: usize = 65535\n"
        "    let x = pick(true)\n"
        "    let y = x\n"
        '    println("{x[i]} {pick(false)[i]} {total(y)}")\n'
        "}\n"
        "fn check_grow() {\n"
        "    let g = grow(Big { id: 1, data: [3; 40000] })\n"
        '    println("{g.id} {g.data[0]} {g.data[39999]}")\n'
        "}\n"
        "fn check_fn_ptr(): u8 {\n"
        "    apply(make, 5)[9]\n"
        "}\n"
        "fn check_closure() {\n"
        "    let i: usize = 65535\n"
        "    let k: u8 = 3\n"
        "    let c = |v: u8| {\n"
        "        let mut a: [u8; 65536] = [k; 65536]\n"
        "        a[9] = v\n"
        "        a\n"
        "    }\n"
        "    let r = c(6)\n"
        '    println("{check_fn_ptr()} {r[9]} {r[i]}")\n'
        "}\n"
        "fn check_any() {\n"
        "    let i: usize = 65535\n"
        "    let s: any Source = Plain { base: 4 }\n"
        "    let r = s.fill(7)\n"
        '    println("{r[9]} {r[i]}")\n'
        "}\n"
        "fn main() {\n"
        "    check_consts()\n"
        "    check_pick()\n"
        "    check_grow()\n"
        "    check_closure()\n"
        "    check_any()\n"
        "}\n",
    )
    (work / "data.bin").write_bytes(bytes(k % 251 for k in range(65536)))

    def limit_memory() -> None:
        resource.setrlimit(resource.RLIMIT_AS, (LARGE_ARRAY_ADDRESS_SPACE, LARGE_ARRAY_ADDRESS_SPACE))

    # macOS rejects RLIMIT_AS below its mapped virtual space (the dyld shared cache alone exceeds 4 GiB), so cap
    # virtual address space on Linux only; both Linux and macOS still check peak RSS below.
    use_as_limit = resource is not None and sys.platform.startswith("linux")

    checks += 1
    try:
        built = subprocess.run(
            [str(burdin), "build", "large.bd", "-o", "large"],
            cwd=str(work),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=300,
            preexec_fn=limit_memory if use_as_limit else None,
            check=False,
        )
    except subprocess.TimeoutExpired:
        built = None
        add_problem("burdin build large.bd: timed out after 300 s")
    if built is not None and built.returncode != 0:
        detail = "\n".join(harness.text(built.stderr).split("\n")[:5])
        limit_note = " (address space limited to 4 GiB)" if use_as_limit else ""
        add_problem(f"burdin build large.bd{limit_note} failed ({built.returncode}): {detail}")
    elif built is not None:
        if resource:
            checks += 1
            # The largest child so far; the earlier fixtures are small. Kilobytes on Linux, bytes on macOS.
            peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
            peak_bytes = peak if sys.platform == "darwin" else peak * 1024
            print(f"large-array fixture: peak resident memory {peak_bytes >> 20} MiB")
            if peak_bytes > LARGE_ARRAY_PEAK_RSS:
                add_problem(f"building 64 KiB arrays used {peak_bytes >> 20} MiB, expected at most 512 MiB")
        checks += 1
        ran = harness.run([harness.executable_in(work, "large")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        expected = "0 1 1 24 7 7\n1 2 65536\n2 3 77\n5 6 3\n7 4"
        if ran.returncode != 0:
            detail = harness.text(ran.stderr).strip()
            add_problem(f"large arrays: exited {ran.returncode} (stderr: {detail!r}, stdout: {output!r})")
        elif output != expected:
            add_problem(f"large arrays: output '{output}', expected '{expected}'")

print(f"Checked code-generation optimizations ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")

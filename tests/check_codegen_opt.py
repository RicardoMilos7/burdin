#!/usr/bin/env python3
"""Checks the code-generation optimizations and the behavior they preserve:
  * drop-flag elimination (issue #427): a local proved moved at every drop site gets no `i1` flag, while a
    conditionally moved local keeps one;
  * bounds-check elision (issue #428): a loop over `0..xs.len()` and a constant index need no check, while an
    out-of-range index still panics;
  * glue deduplication (issue #426): two same-shaped types share one drop-glue function;
  * wide-enum dispatch and drops (issue #1415): an unguarded `match` whose arms bind or ignore variant payloads
    dispatches on the tag with one `switch` (not a compare chain), and an enum's per-variant drop switch is
    generated once in its drop-glue function and called from drop sites, not inlined at each site;
  * the `Option<Heap<T>>` niche (issue #1415): a two-variant enum with one unit variant and one plain-`Heap`
    variant is a single pointer (null reads as the unit variant), so `Option<Heap<T>>` is 8 bytes, not 16;
  * large arrays (issue #1156): 64 KiB arrays build in linear memory and run, as constants (`static`, `const`,
    `embed`: a literal is one constant, not one `insertvalue` per element) and as values that are copied, passed by
    value, returned, chosen by `if`, kept in a struct field, and returned through a closure and an `any` method.
    LLVM's instruction selection fails on a whole value of 65536 elements, so such values live in memory;
  * safepoint loop versioning (issue #1457): in optimized builds of programs that use tasks, eligible loops are
    versioned on `in_task()` at loop entry so plain OS threads run without safepoint overhead and LLVM can hoist
    loads, elide bounds checks, and vectorize the fast path.

The checks read the unoptimized `--emit-ir` text, so they do not depend on the optimization pipeline.
Needs a built driver. CARROT selects it, like tests/run_tests.py.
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


carrot = harness.require_carrot()


def expect_count(description: str, path, pattern: str, expected: int) -> None:
    global checks
    checks += 1
    count = harness.count_lines_containing(harness.read_bytes(path), pattern.encode())
    if count != expected:
        add_problem(f"{description}: {count} occurrences of '{pattern}', expected {expected}")


with harness.temporary_dir("carrot-opt-") as work:
    # --- Drop flags (issue #427) --------------------------------------------------
    harness.write_text(
        work / "flags.ct",
        "fn take(s: &String): i32 {\n"
        "    s.len() as i32\n"
        "}\n"
        "fn always(): i32 {\n"
        '    let s = String.from("always")\n'
        "    take(&s)\n"
        "}\n"
        "fn maybe(c: bool): i32 {\n"
        '    let s = String.from("maybe")\n'
        "    if c { take(&s) } else { 0 }\n"
        "}\n"
        "fn main() {\n"
        "    println((always() + maybe(false)).to_string())\n"
        "}\n",
    )
    built = harness.run(
        [carrot, "build", "flags.ct", "--emit-ir", "flags.ll", "-o", "flags"], cwd=work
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
        add_problem(f"carrot build flags.ct: {harness.text(built.stderr).rstrip(chr(10))}")

    # --- Bounds-check elision (issue #428) ---------------------------------------
    harness.write_text(
        work / "bounds.ct",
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
        [carrot, "build", "bounds.ct", "--emit-ir", "bounds.ll", "-o", "bounds"], cwd=work
    )
    if built.returncode == 0:
        expect_count("bounds-check elision (loop and constant index)", work / "bounds.ll", "bounds.fail", 0)
        checks += 1
        ran = harness.run([harness.executable_in(work, "bounds")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        if output != "12":
            add_problem(f"bounds-check elision changed the output: '{output}', expected '12'")
    else:
        add_problem(f"carrot build bounds.ct: {harness.text(built.stderr).rstrip(chr(10))}")

    harness.write_text(
        work / "oob.ct",
        "fn main() {\n"
        "    let xs = [1, 2, 3]\n"
        "    let i: usize = 5\n"
        "    println(xs[i].to_string())\n"
        "}\n",
    )
    checks += 1
    ran = harness.run([carrot, "run", "oob.ct"], cwd=work)
    if ran.returncode == 0:
        add_problem("out-of-range indexing did not panic")
    elif b"index out of bounds" not in ran.stderr:
        detail = "\n".join(harness.text(ran.stderr).split("\n")[:5])
        add_problem(f"out-of-range indexing did not report a bounds panic: {detail}")

    # --- Glue deduplication (issue #426) ----------------------------------------
    harness.write_text(
        work / "glue.ct",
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
        [carrot, "build", "glue.ct", "--emit-ir", "glue.ll", "-o", "glue"], cwd=work
    )
    if built.returncode == 0:
        # `Heap<A>` and `Heap<B>` have the same shape, so their drop glue is generated once.
        expect_count("glue deduplication", work / "glue.ll", "define internal void @carrot.drop", 1)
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
        add_problem(f"carrot build glue.ct: {harness.text(built.stderr).rstrip(chr(10))}")

    # --- Drop glue is not shared across payload types (issue #1415) ----------------
    # `Option<Alpha>` and `Option<Beta>` both keyed as `clone.Option` under the old structural key, so the
    # second instantiation's drop ran the first's Drop impl. Drop keys are field-based instead.
    harness.write_text(
        work / "dropglue.ct",
        "struct Alpha {\n"
        "    id: i32,\n"
        "}\n"
        "Alpha: Drop {\n"
        "    fn drop(&mut self) {\n"
        '        println("drop Alpha({})", self.id)\n'
        "    }\n"
        "}\n"
        "struct Beta {\n"
        "    id: i32,\n"
        "}\n"
        "Beta: Drop {\n"
        "    fn drop(&mut self) {\n"
        '        println("drop Beta({})", self.id)\n'
        "    }\n"
        "}\n"
        "fn main() {\n"
        "    let b = Option.Some(Beta { id: 2 })\n"
        "    let a = Option.Some(Alpha { id: 1 })\n"
        '    println("end {a.is_some()} {b.is_some()}")\n'
        "}\n",
    )
    built = harness.run([carrot, "build", "dropglue.ct", "-o", "dropglue"], cwd=work)
    checks += 1
    if built.returncode == 0:
        ran = harness.run([harness.executable_in(work, "dropglue")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        expected = "end true true\ndrop Alpha(1)\ndrop Beta(2)"
        if output != expected:
            add_problem(f"drop-glue sharing changed the output: '{output}', expected '{expected}'")
    else:
        add_problem(f"carrot build dropglue.ct: {harness.text(built.stderr).rstrip(chr(10))}")

    # --- Wide-enum dispatch and outlined enum drops (issue #1415) ------------------
    wide_variants = 64
    enum_lines = ["enum Wide {"]
    arm_lines = []
    for i in range(wide_variants):
        if i % 2 == 0:
            enum_lines.append(f"    V{i}(i32)")
            arm_lines.append(f"        Wide.V{i}(x) => x as i64,")
        else:
            enum_lines.append(f"    V{i}(String)")
            arm_lines.append(f"        Wide.V{i}(x) => x.len() as i64,")
    enum_lines.append("}")
    wide_src = "\n".join(enum_lines) + "\nfn describe(e: &Wide): i64 {\n    match *e {\n" + "\n".join(arm_lines) + "\n    }\n}\n"
    wide_src += (
        "fn main() {\n"
        '    let a = Wide.V1(String.from("abcd"))\n'
        "    let b = Wide.V2(5)\n"
        '    let c = Wide.V3(String.from("xy"))\n'
        '    println("{describe(&a) + describe(&b) + describe(&c)}")\n'
        "}\n"
    )
    harness.write_text(work / "wide.ct", wide_src)
    built = harness.run([carrot, "build", "wide.ct", "--emit-ir", "wide.ll", "-o", "wide"], cwd=work)
    if built.returncode == 0:
        ir = harness.text(harness.read_bytes(work / "wide.ll"))
        functions = [chunk for chunk in ir.split("\ndefine ") if "@carrot.describe(" in chunk or "@carrot.main(" in chunk or "@carrot.drop" in chunk]
        describe = next((f for f in functions if "@carrot.describe(" in f), "")
        checks += 1
        if "switch i32" not in describe or "icmp eq i32 %tag" in describe:
            add_problem("wide match: describe does not dispatch on the tag with one switch (compare chain found)")
        enum_drops = [f for f in functions if "enum.drop" in f]
        main_fn = next((f for f in functions if "@carrot.main(" in f), "")
        checks += 1
        if len(enum_drops) != 1 or "enum.drop" in main_fn:
            add_problem(
                f"wide enum drop: expected the per-variant drop switch in exactly one glue function and none "
                f"inlined in main, found {len(enum_drops)} glue functions and main={'enum.drop' in main_fn}"
            )
        checks += 1
        ran = harness.run([harness.executable_in(work, "wide")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        if output != "11":
            add_problem(f"wide-enum fixture changed the output: '{output}', expected '11'")
    else:
        add_problem(f"carrot build wide.ct: {harness.text(built.stderr).rstrip(chr(10))}")

    # --- The Option<Heap<T>> niche (issue #1415) -----------------------------------
    harness.write_text(
        work / "niche.ct",
        "struct Slot {\n"
        "    v: Option<Heap<i32>>\n"
        "}\n"
        "fn score(slot: &Slot): i32 {\n"
        "    match slot.v {\n"
        "        Option.Some(h) => (*h).clone(),\n"
        "        Option.None => 2,\n"
        "    }\n"
        "}\n"
        "fn main() {\n"
        "    let some = Slot { v: Option.Some(Heap.new(3)) }\n"
        "    let none = Slot { v: Option.None }\n"
        "    let cloned = Slot { v: some.v.clone() }\n"
        '    println("{score(&some) + score(&none) + score(&cloned)}")\n'
        "}\n",
    )
    built = harness.run([carrot, "build", "niche.ct", "--emit-ir", "niche.ll", "-o", "niche"], cwd=work)
    if built.returncode == 0:
        ir = harness.text(harness.read_bytes(work / "niche.ll"))
        main_fn = next((c for c in ir.split("\ndefine ") if "@carrot.main(" in c), "")
        checks += 1
        if "alloca { { ptr } }" not in main_fn or "{ i32, [1 x i64] }" in main_fn:
            add_problem("niche: Option<Heap<i32>> is not laid out as a single pointer (expected alloca { { ptr } })")
        checks += 1
        ran = harness.run([harness.executable_in(work, "niche")], cwd=work)
        output = harness.text(ran.stdout).rstrip("\n")
        if output != "8":
            add_problem(f"niche fixture changed the output: '{output}', expected '8' (3 + 2 + 3)")
    else:
        add_problem(f"carrot build niche.ct: {harness.text(built.stderr).rstrip(chr(10))}")

    # --- Large constant arrays (issue #1156) ---------------------------------------
    harness.write_text(
        work / "large.ct",
        "static mut BUF: [u8; 65536] = [0; 65536]\n"
        'const DATA: [u8; 65536] = embed("data.bin")\n'
        "const SEVENS: [u8; 65536] = [7; 65536]\n"
        "struct Big {\n"
        "    id: u32\n"
        "    data: [u16; 40000]\n"
        "}\n"
        "interface Source {\n"
        "    fn fill(&self, v: u8): [u8; 65536]\n"
        "}\n"
        "struct Plain {\n"
        "    base: u8\n"
        "}\n"
        "Plain: Source {\n"
        "    fn fill(&self, v: u8): [u8; 65536] {\n"
        "        let mut a: [u8; 65536] = [self.base; 65536]\n"
        "        a[9] = v\n"
        "        a\n"
        "    }\n"
        "}\n"
        "fn total(a: [u8; 65536]): u64 {\n"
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
        "fn grow(b: Big): Big {\n"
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
            [str(carrot), "build", "large.ct", "-o", "large"],
            cwd=str(work),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=300,
            preexec_fn=limit_memory if use_as_limit else None,
            check=False,
        )
    except subprocess.TimeoutExpired:
        built = None
        add_problem("carrot build large.ct: timed out after 300 s")
    if built is not None and built.returncode != 0:
        detail = "\n".join(harness.text(built.stderr).split("\n")[:5])
        limit_note = " (address space limited to 4 GiB)" if use_as_limit else ""
        add_problem(f"carrot build large.ct{limit_note} failed ({built.returncode}): {detail}")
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

    # --- Safepoint loop versioning (issue #1457) ---------------------------------
    scan_body = (
        "fn count_lines(buf: &[u8]): usize {\n"
        "    let mut i: usize = 0\n"
        "    let mut count: usize = 0\n"
        "    let n = buf.len()\n"
        "    while i < n {\n"
        "        if buf[i] == 10 {\n"
        "            count = count + 1\n"
        "        }\n"
        "        i = i + 1\n"
        "    }\n"
        "    count\n"
        "}\n"
    )
    scan_main_body = (
        "    let mut buf: List<u8> = List.with_capacity(4_000_000)\n"
        "    let mut k: usize = 0\n"
        "    while k < 4_000_000 {\n"
        "        buf.push((k % 64) as u8)\n"
        "        k = k + 1\n"
        "    }\n"
        "    let slice = buf.as_slice()\n"
        "    let mut total: usize = 0\n"
        "    let start = time.Instant.now()\n"
        "    let mut r = 0\n"
        "    while r < 20 {\n"
        "        total = total + count_lines(&slice)\n"
        "        r = r + 1\n"
        "    }\n"
        "    let elapsed = start.elapsed().as_micros()\n"
        '    println("{total} {elapsed}")\n'
        "}\n"
    )
    harness.write_text(
        work / "scan_no_task.ct",
        "use std.time\n\n" + scan_body + "\nfn main() {\n" + scan_main_body,
    )
    harness.write_text(
        work / "scan_with_task.ct",
        "use std.time\nuse std.task\n\n"
        + scan_body
        + "\nfn main() {\n    let h = task.spawn(|| {})\n    h.join()\n"
        + scan_main_body,
    )
    built_no_task = harness.run(
        [carrot, "build", "scan_no_task.ct", "--release", "-o", "scan_no_task"], cwd=work
    )
    built_with_task = harness.run(
        [carrot, "build", "scan_with_task.ct", "--release", "--emit-ir", "scan_with_task.ll", "-o", "scan_with_task"],
        cwd=work,
    )
    if built_no_task.returncode != 0:
        add_problem(f"carrot build scan_no_task.ct: {harness.text(built_no_task.stderr).rstrip(chr(10))}")
    elif built_with_task.returncode != 0:
        add_problem(f"carrot build scan_with_task.ct: {harness.text(built_with_task.stderr).rstrip(chr(10))}")
    else:
        ir_bytes = harness.read_bytes(work / "scan_with_task.ll")
        checks += 1
        if b"safepoint.in_task" not in ir_bytes or b"loop.notask:" not in ir_bytes:
            add_problem("safepoint loop versioning: expected safepoint.in_task and loop.notask in release IR")
        checks += 1
        if b"memory(read)" not in ir_bytes:
            add_problem("safepoint loop versioning: expected carrot_rt_tls_get to be memory(read)")

        def measure(exe_name: str):
            times = []
            for _ in range(3):
                ran = harness.run([harness.executable_in(work, exe_name)], cwd=work)
                if ran.returncode != 0:
                    add_problem(f"{exe_name}: exited {ran.returncode}")
                    return None
                parts = harness.text(ran.stdout).strip().split()
                if len(parts) != 2 or parts[0] != "1250000":
                    add_problem(f"{exe_name}: unexpected output {harness.text(ran.stdout)!r}")
                    return None
                times.append(int(parts[1]))
            times.sort()
            return times[1]

        checks += 1
        t_no_task = measure("scan_no_task")
        t_with_task = measure("scan_with_task")
        if t_no_task is not None and t_with_task is not None:
            ratio = t_with_task / max(t_no_task, 1)
            print(f"safepoint loop versioning: no-task {t_no_task} us, with-task {t_with_task} us ({ratio:.2f}x)")
            if ratio > 1.25:
                add_problem(
                    f"safepoint loop versioning: with-task ({t_with_task} us) is {ratio:.2f}x slower than "
                    f"no-task ({t_no_task} us), expected <= 1.25x"
                )

print(f"Checked code-generation optimizations ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")

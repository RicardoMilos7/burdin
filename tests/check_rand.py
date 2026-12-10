#!/usr/bin/env python3
"""Checks the `rand` official package (stage 3, issue #570).

Runs:
  * `burdin test packages/rand` (debug and --release)
  * Fixture-driven conformance driver using `use rand` (verifying implicit
    official-package resolution and `burdin.lock` pinning with `source = "official"`),
    known-answer stability vectors for Pcg32, Xoshiro256StarStar, ChaCha8Rng,
    ChaCha12Rng, and ChaCha20Rng, OsRng entropy checks, distributions, and
    List<T> shuffling/sampling.
"""

import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "rand"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use rand.{
    ChaCha12Rng,
    ChaCha20Rng,
    ChaCha8Rng,
    Normal,
    OsRng,
    Pcg32,
    WeightedIndex,
    Xoshiro256StarStar,
}

fn main() {
    let args = env.args()
    let mode = args[1]

    if mode.as_str() == "vectors" {
        let mut pcg = Pcg32.new(42, 54)
        println("pcg32_42_54 {:x} {:x} {:x} {:x}", pcg.next_u32(), pcg.next_u32(), pcg.next_u32(), pcg.next_u32())

        let mut pcg_def = Pcg32.from_seed(42)
        println(
            "pcg32_seed42 {:x} {:x} {:x} {:x}",
            pcg_def.next_u32(),
            pcg_def.next_u32(),
            pcg_def.next_u32(),
            pcg_def.next_u32(),
        )

        let mut xosh = Xoshiro256StarStar.from_seed(42)
        println(
            "xoshiro_seed42 {:x} {:x} {:x} {:x}",
            xosh.next_u64(),
            xosh.next_u64(),
            xosh.next_u64(),
            xosh.next_u64(),
        )

        let mut c8 = ChaCha8Rng.from_u64(42)
        println("chacha8_seed42 {:x} {:x} {:x} {:x}", c8.next_u32(), c8.next_u32(), c8.next_u32(), c8.next_u32())

        let mut c12 = ChaCha12Rng.from_u64(42)
        println("chacha12_seed42 {:x} {:x} {:x} {:x}", c12.next_u32(), c12.next_u32(), c12.next_u32(), c12.next_u32())

        let mut c20 = ChaCha20Rng.from_u64(42)
        println("chacha20_seed42 {:x} {:x} {:x} {:x}", c20.next_u32(), c20.next_u32(), c20.next_u32(), c20.next_u32())
    } else if mode.as_str() == "smoke" {
        // High-level API smoke test: ranges, distributions, weighted choice, shuffle, OsRng.
        let mut r = rand.seeded(1234)
        let n = r.range_i64(-50, 50).unwrap()
        assert(n >= -50 && n < 50)

        let norm = Normal.new(0.0, 1.0).unwrap()
        let _ = norm.sample(&mut r)
        let _ = r.exponential(1.5).unwrap()
        let _ = r.poisson(4.0).unwrap()
        let _ = r.binomial(10, 0.5).unwrap()
        let _ = r.gamma(2.0, 1.0).unwrap()

        let w: [f64; 3] = [1.0, 2.0, 7.0]
        let wi = WeightedIndex.new(w[0..3]).unwrap()
        assert(wi.sample(&mut r) < 3)

        let mut items = List<i64>.new()
        items.push(1)
        items.push(2)
        items.push(3)
        items.push(4)
        r.shuffle(&mut items)
        assert_eq(items.len(), 4)
        let picked = r.sample(items.as_slice(), 2)
        assert_eq(picked.len(), 2)

        let mut os = OsRng.new()
        assert(os.next_u64() != os.next_u64())
        println("ok smoke")
    }
}
"""


def main() -> int:
    burdin = harness.require_burdin()

    # 1. Package unit tests in debug and release.
    for extra in ([], ["--release"]):
        label = "release" if extra else "debug"
        proc = subprocess.run(
            [str(burdin), "test", str(PACKAGES / "rand"), *extra],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        check(
            proc.returncode == 0,
            f"burdin test packages/rand ({label}) failed:\n{proc.stdout}{proc.stderr}",
        )

    # 2. External package using `use rand` (implicit official package + lockfile pin).
    with tempfile.TemporaryDirectory(prefix="burdin_rand_check_") as tmp:
        pkg = Path(tmp) / "app"
        (pkg / "src").mkdir(parents=True)
        (pkg / "burdin.toml").write_text(
            '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2027"\n',
            encoding="utf-8",
        )
        (pkg / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        out_bin = pkg / ("app.exe" if sys.platform == "win32" else "app")
        build = subprocess.run(
            [str(burdin), "build", str(pkg), "-o", str(out_bin)],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        check(
            build.returncode == 0,
            f"burdin build with `use rand` failed:\n{build.stdout}{build.stderr}",
        )
        if build.returncode != 0:
            return finish()

        lock_path = pkg / "burdin.lock"
        check(lock_path.exists(), "burdin.lock was not written")
        if lock_path.exists():
            lock_text = lock_path.read_text(encoding="utf-8")
            check('name = "rand"' in lock_text, 'burdin.lock missing `name = "rand"`')
            check('source = "official"' in lock_text, 'burdin.lock missing `source = "official"`')

        # Known-answer vectors.
        vec_proc = subprocess.run(
            [str(out_bin), "vectors"],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        check(
            vec_proc.returncode == 0,
            f"vectors run failed:\n{vec_proc.stdout}{vec_proc.stderr}",
        )
        expected_lines = [
            line.strip()
            for line in (FIXTURES / "vectors.txt").read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.strip().startswith("#")
        ]
        actual_lines = [line.strip() for line in vec_proc.stdout.splitlines() if line.strip()]
        check(
            actual_lines == expected_lines,
            f"generator vectors mismatch:\nexpected: {expected_lines}\nactual:   {actual_lines}",
        )

        # Smoke test.
        smoke_proc = subprocess.run(
            [str(out_bin), "smoke"],
            cwd=ROOT,
            capture_output=True,
            text=True,
        )
        check(
            smoke_proc.returncode == 0 and smoke_proc.stdout.strip() == "ok smoke",
            f"smoke run failed:\n{smoke_proc.stdout}{smoke_proc.stderr}",
        )

    return finish()


def finish() -> int:
    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"{len(problems)} failure(s) out of {checks} checks.", file=sys.stderr)
        return 1
    print(f"rand check passed ({checks} checks).")
    return 0


if __name__ == "__main__":
    sys.exit(main())

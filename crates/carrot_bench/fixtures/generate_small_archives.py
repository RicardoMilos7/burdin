#!/usr/bin/env python3
"""Generate deterministic local Carrot packages for a one-CGU archive benchmark."""

import argparse
from pathlib import Path


# Small arithmetic bodies get past argv/link startup without intentionally making any archive
# exceed the two-unit threshold. Confirm archive member counts on the measured compiler/profile.
FUNCTIONS = 24
STEPS = 8
MODULUS = 97


def write(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8", newline="\n")


def manifest(name):
    return f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2027"\n'


def salt(package, function, step):
    return (3 * package + 5 * function + 7 * step) % MODULUS


def library(package):
    lines = []
    golden = 0
    for function in range(FUNCTIONS):
        name = f"step_{function:03}"
        lines += [f"fn {name}(input: i64): i64 {{", "    let mut value = input"]
        value = 11 + package + function
        for step in range(STEPS):
            add = salt(package, function, step)
            lines.append(f"    value = (value * 3 + {add}) % {MODULUS}")
            value = (value * 3 + add) % MODULUS
        lines += ["    value", "}", ""]
        golden += value
    lines += ["fn measure(input: i64): i64 {", "    let mut sum: i64 = 0"]
    for function in range(FUNCTIONS):
        lines.append(f"    sum = sum + step_{function:03}(input + {function})")
    lines += ["    sum", "}", ""]
    return "\n".join(lines), golden


def generate(root, packages):
    root.mkdir(parents=True, exist_ok=False)
    names = [f"perf_archive_{i:03}" for i in range(packages)]
    golden = 0
    for i, name in enumerate(names):
        source, subtotal = library(i)
        write(root / name / "carrot.toml", manifest(name))
        write(root / name / "src" / f"{name}.ct", source)
        golden += subtotal
    deps = "".join(f'{name} = {{ path = "../{name}" }}\n' for name in names)
    write(root / "app" / "carrot.toml", f"{manifest('app')}\n[dependencies]\n{deps}")
    uses = "\n".join(f"use {name}" for name in names)
    calls = "\n".join(f"    sum = sum + {name}.measure({11 + i})" for i, name in enumerate(names))
    write(root / "app" / "src" / "main.ct", f'{uses}\n\nfn main() {{\n    let mut sum: i64 = 0\n{calls}\n'
          '    println("{}", sum)\n}\n')
    write(root / "app.stdout", f"{golden}\n")
    write(root / "std-only.ct", "fn main() {}\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path, help="new directory for the fixture; existing paths are rejected")
    parser.add_argument("--packages", type=int, default=24, help="independent local libraries (default: 24)")
    args = parser.parse_args()
    if not 1 <= args.packages <= 64:
        parser.error("--packages must be between 1 and 64")
    generate(args.root, args.packages)


if __name__ == "__main__":
    main()

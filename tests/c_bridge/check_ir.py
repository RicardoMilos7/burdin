"""Compare Carrot's C ABI signatures with clang and the six committed ABI goldens."""
from pathlib import Path
import argparse
import os
import re
import shutil
import subprocess
import tempfile

TARGETS = [f"{arch}-{os}" for arch in ("x86_64", "aarch64") for os in ("unknown-linux-gnu", "apple-darwin", "pc-windows-msvc")]
ROOT = Path(__file__).resolve().parents[2]
FIXTURE = Path(__file__).resolve().parent / "ir"


def run(args):
    p = subprocess.run([str(x) for x in args], cwd=ROOT, capture_output=True, text=True, timeout=300)
    if p.returncode:
        raise AssertionError(f"{' '.join(map(str, args))}\n{p.stdout}\n{p.stderr}")


def configure_archiver(clang):
    """Let the driver's static-library step find LLVM's cross-format `ar`."""
    if os.environ.get("CARROT_AR") or shutil.which("llvm-ar"):
        return
    roots = []
    prefix = os.environ.get("LLVM_SYS_231_PREFIX")
    if prefix:
        roots.append(Path(prefix) / "bin")
    clang_path = shutil.which(clang)
    if clang_path:
        roots.append(Path(clang_path).resolve().parent)
    for root in roots:
        found = shutil.which("llvm-ar", path=str(root)) or shutil.which("llvm-ar-23", path=str(root))
        if found:
            os.environ["CARROT_AR"] = found
            return
    raise AssertionError("llvm-ar not found on PATH or beside clang; set CARROT_AR")


def split_list(text):
    parts, start, depth = [], 0, 0
    for i, c in enumerate(text):
        if c in "([{<": depth += 1
        elif c in ")]}>": depth -= 1
        elif c == "," and depth == 0:
            parts.append(text[start:i].strip())
            start = i + 1
    if text[start:].strip(): parts.append(text[start:].strip())
    return parts


def signatures(text, arm):
    aliases = dict(re.findall(r"^(%[\w.]+) = type (.+)$", text, re.M))

    def expand(t):
        for name, value in aliases.items():
            t = re.sub(re.escape(name) + r"(?![\w.])", lambda _: value, t)
        return t

    def ty(t):
        t = expand(t).strip()
        if arm and t.startswith("{"):
            floats = re.findall(r"\b(float|double)\b", t)
            if floats and len(set(floats)) == 1 and not re.search(r"\b(?:i\d+|ptr)\b", t):
                # A nested homogeneous aggregate has the same HFA return convention.
                count = sum(int(n) for n in re.findall(r"\[(\d+) x (?:float|double)\]", t))
                count += len(floats) - len(re.findall(r"\[\d+ x (?:float|double)\]", t))
                return f"hfa({floats[0]},{count})"
        return re.sub(r"\s+", "", t)

    def leading_type(s):
        if s.startswith(("{", "[", "<")):
            depth = 0
            for i, c in enumerate(s):
                if c in "[{<": depth += 1
                elif c in "]}>":
                    depth -= 1
                    if depth == 0: return s[:i+1]
        return s.split()[0]

    output = []
    for line in text.splitlines():
        match = re.match(r"define (.+) @(probe_\w+)\((.*)\)(?: [^{]*)? \{", line)
        if not match: continue
        head, name, args = match.groups()
        # Strip definition linkage before the result type.
        head = re.sub(r"^(?:(?:dso_local|dllexport|hidden|local_unnamed_addr) )+", "", head)
        params = []
        for arg in split_list(args):
            kind = leading_type(arg)
            for attribute in ("sret", "byval"):
                if re.search(r"\b" + attribute + r"\(", arg): kind += ":" + attribute
            params.append(ty(kind))
        output.append(f"{name}: {ty(head)}({','.join(params)})")
    assert len(output) == 7, output
    return "\n".join(sorted(output)) + "\n"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--carrot", required=True)
    parser.add_argument("--clang", default="clang")
    parser.add_argument("--update-goldens", action="store_true")
    args = parser.parse_args()
    args.carrot = str(Path(args.carrot).resolve())
    configure_archiver(args.clang)
    with tempfile.TemporaryDirectory(prefix="carrot-c-abi-") as temp:
        work = Path(temp)
        for target in TARGETS:
            c_ir, carrot_ir = work / f"{target}.c.ll", work / f"{target}.ct.ll"
            run([args.clang, "-target", target, "-S", "-emit-llvm", FIXTURE / "abi.c", "-o", c_ir])
            expected = signatures(c_ir.read_text(), target.startswith("aarch64"))
            golden = FIXTURE / f"{target}.txt"
            if args.update_goldens: golden.write_text(expected)
            assert golden.read_text() == expected, f"clang ABI changed for {target}"
            run([args.carrot, "build", FIXTURE, "--target", target, "--emit-ir", carrot_ir, "-o", work / f"{target}.a"])
            actual = signatures(carrot_ir.read_text(), target.startswith("aarch64"))
            assert actual == expected, f"{target}\nclang:\n{expected}Carrot:\n{actual}"
            print(f"C ABI IR matches clang: {target}")


if __name__ == "__main__": main()

#!/usr/bin/env python3
"""Checks `[[bin]]` targets, `src/bin/*.ct`, and `carrot install` (`spec/packages.md`, PKG35-PKG37, issue #348).

Needs a built driver. CARROT selects it, like tests/run_tests.py.
"""

import os
import subprocess
import sys
from pathlib import Path

import harness

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


carrot = harness.require_carrot()
EXE = ".exe" if harness.PLATFORM == "windows" else ""


def run_carrot(*args: str, cwd: Path, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[bytes]:
    merged = os.environ.copy()
    merged["CARROT_NO_MODIFY_PATH"] = "1"
    if env:
        merged.update(env)
    return subprocess.run([str(carrot), *args], cwd=cwd, env=merged, capture_output=True)


def stdout(proc: subprocess.CompletedProcess[bytes]) -> str:
    return proc.stdout.decode("utf-8", errors="replace")


def stderr(proc: subprocess.CompletedProcess[bytes]) -> str:
    return proc.stderr.decode("utf-8", errors="replace")


with harness.temporary_dir("carrot-install-") as work:
    home = work / "home"
    root = work / "root"
    env = {"CARROT_HOME": str(home)}

    # 1. Package with src/main.ct, src/bin/*.ct, src/bin/*/main.ct, [[bin]], and shared src/helpers.ct.
    pkg = work / "multi"
    (pkg / "src" / "bin" / "gamma").mkdir(parents=True)
    harness.write_text(
        pkg / "carrot.toml",
        '[package]\nname = "multi"\nversion = "0.2.0"\n\n[[bin]]\nname = "delta"\npath = "src/custom_delta.ct"\n',
    )
    harness.write_text(pkg / "src" / "helpers.ct", 'fn greet(who: str) { println("hello {}", who) }\n')
    harness.write_text(pkg / "src" / "main.ct", 'use helpers\nfn main() { helpers.greet("main") }\n')
    harness.write_text(pkg / "src" / "bin" / "alpha.ct", 'use helpers\nfn main() { helpers.greet("alpha") }\n')
    harness.write_text(pkg / "src" / "bin" / "gamma" / "main.ct", 'fn main() { println("gamma") }\n')
    harness.write_text(pkg / "src" / "custom_delta.ct", 'fn main() { println("delta") }\n')

    # `carrot build` builds all binary targets of the package.
    build_dir = work / "build_out"
    build_dir.mkdir()
    built = run_carrot("build", str(pkg), cwd=build_dir, env=env)
    check(built.returncode == 0, f"`carrot build` multi-bin failed: {stderr(built)[:500]}")
    for name, expected in [("multi", "hello main"), ("alpha", "hello alpha"), ("gamma", "gamma"), ("delta", "delta")]:
        exe = build_dir / f"{name}{EXE}"
        check(exe.is_file(), f"`carrot build` did not write {exe.name}")
        if exe.is_file():
            ran = subprocess.run([str(exe)], cwd=work, capture_output=True)
            check(ran.returncode == 0 and stdout(ran).strip() == expected, f"{exe.name} printed {stdout(ran)!r}")

    # 2. `carrot install --path <dir>` into CARROT_HOME/bin (and PATH warning when not on PATH).
    inst = run_carrot("install", "--path", str(pkg), "--bin", "alpha", "--version", "0.2.0", cwd=work, env=env)
    check(inst.returncode == 0, f"`carrot install --path` failed: {stderr(inst)[:500]}")
    check(
        "Compiling alpha (release)..." in stdout(inst) and "Installed alpha ->" in stdout(inst),
        f"expected progress messages in stdout, got:\n{stdout(inst)}",
    )
    alpha_installed = home / "bin" / f"alpha{EXE}"
    check(alpha_installed.is_file(), "installed binary missing in CARROT_HOME/bin")
    check("be sure to add" in stderr(inst), f"expected PATH warning in stderr, got:\n{stderr(inst)}")
    if alpha_installed.is_file():
        # Run outside package dir to verify std is self-contained.
        ran = subprocess.run([str(alpha_installed)], cwd=work, capture_output=True)
        check(ran.returncode == 0 and stdout(ran).strip() == "hello alpha", f"installed alpha printed {stdout(ran)!r}")

    # 3. Refuses overwrite without --force, succeeds with --force.
    reinst = run_carrot("install", "--path", str(pkg), "--bin", "alpha", cwd=work, env=env)
    check(reinst.returncode == 1, f"expected exit 1 without --force, got {reinst.returncode}")
    check("--force" in stderr(reinst), f"expected --force hint in stderr: {stderr(reinst)}")

    forced = run_carrot("install", "--path", str(pkg), "--bin", "alpha", "--force", cwd=work, env=env)
    check(forced.returncode == 0, f"`carrot install --force` failed: {stderr(forced)}")

    quiet_inst = run_carrot("install", "--path", str(pkg), "--bin", "alpha", "--force", "--quiet", cwd=work, env=env)
    check(quiet_inst.returncode == 0, f"`carrot install --quiet` failed: {stderr(quiet_inst)}")
    check(stdout(quiet_inst).strip() == "", f"expected empty stdout with --quiet, got:\n{stdout(quiet_inst)}")

    # 4. --version mismatch fails.
    bad_ver = run_carrot("install", "--path", str(pkg), "--version", "9.9.9", "--force", cwd=work, env=env)
    check(bad_ver.returncode == 1, f"expected exit 1 on --version mismatch, got {bad_ver.returncode}")
    check("0.2.0" in stderr(bad_ver), f"expected actual version in error: {stderr(bad_ver)}")

    # 5. --root and --bins and --list.
    inst_root = run_carrot("install", "--path", str(pkg), "--bins", "--root", str(root), cwd=work, env=env)
    check(inst_root.returncode == 0, f"`carrot install --root --bins` failed: {stderr(inst_root)[:500]}")
    for name in ["multi", "alpha", "gamma", "delta"]:
        check((root / "bin" / f"{name}{EXE}").is_file(), f"missing {name} in --root/bin")

    listed = run_carrot("install", "--list", "--root", str(root), cwd=work, env=env)
    check(listed.returncode == 0, f"`carrot install --list` failed: {stderr(listed)}")
    check("multi v0.2.0" in stdout(listed) and f"alpha{EXE}" in stdout(listed), f"unexpected --list output:\n{stdout(listed)}")

    # 6. --git install from a local git repository.
    git_src = work / "git_tool"
    (git_src / "src").mkdir(parents=True)
    harness.write_text(git_src / "carrot.toml", '[package]\nname = "git_tool"\nversion = "0.1.0"\n')
    harness.write_text(git_src / "src" / "main.ct", 'fn main() { println("from git") }\n')
    subprocess.run(["git", "init", "-q"], cwd=git_src, check=True)
    subprocess.run(["git", "config", "user.email", "test@example.com"], cwd=git_src, check=True)
    subprocess.run(["git", "config", "user.name", "Test"], cwd=git_src, check=True)
    subprocess.run(["git", "add", "."], cwd=git_src, check=True)
    subprocess.run(["git", "commit", "-q", "-m", "init"], cwd=git_src, check=True)
    subprocess.run(["git", "tag", "v0.1.0"], cwd=git_src, check=True)

    git_url = git_src.as_uri()
    inst_git = run_carrot("install", "--git", git_url, "--tag", "v0.1.0", cwd=work, env=env)
    check(inst_git.returncode == 0, f"`carrot install --git` failed: {stderr(inst_git)[:500]}")
    check(
        f"Fetching {git_url}..." in stdout(inst_git)
        and "Compiling git_tool (release)..." in stdout(inst_git)
        and "Installed git_tool ->" in stdout(inst_git),
        f"expected git progress messages in stdout, got:\n{stdout(inst_git)}",
    )
    git_exe = home / "bin" / f"git_tool{EXE}"
    check(git_exe.is_file(), "git_tool binary missing in CARROT_HOME/bin")
    if git_exe.is_file():
        ran = subprocess.run([str(git_exe)], cwd=work, capture_output=True)
        check(ran.returncode == 0 and stdout(ran).strip() == "from git", f"git_tool printed {stdout(ran)!r}")

    # 7. Error paths: no registry yet, usage errors.
    no_reg = run_carrot("install", "some_pkg", cwd=work, env=env)
    check(no_reg.returncode == 1 and "no package registry" in stderr(no_reg), f"unexpected registry error: {stderr(no_reg)}")

    dot_err = run_carrot("install", ".", cwd=work, env=env)
    check(dot_err.returncode == 2 and "--path ." in stderr(dot_err), f"unexpected `.` error: {stderr(dot_err)}")

    no_args = run_carrot("install", cwd=work, env=env)
    check(no_args.returncode == 2, f"expected exit 2 with no args, got {no_args.returncode}")

print(f"check_install: {checks} checks")
sys.exit(harness.report_problems(problems))

#!/usr/bin/env python3
"""Build native Radish examples and smoke-test applications without a display."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parent.parent
EXE = ".exe" if os.name == "nt" else ""


def main():
    subprocess.run(
        [sys.executable, ROOT / "packages" / "radish" / "tools" / "test_stage.py"],
        cwd=ROOT, check=True, timeout=60,
    )
    compiler = os.environ.get("CARROT", str(ROOT / "target" / "ci" / ("carrot" + EXE)))
    env = os.environ.copy()
    env.setdefault("CARROT_PACKAGES", str(ROOT / "packages"))

    def run(*args, capture=False):
        result = subprocess.run(
            [compiler, *map(str, args)], cwd=ROOT, env=env, check=True,
            text=True, stdout=subprocess.PIPE if capture else None, timeout=300,
        )
        return result.stdout.strip() if capture else None

    for name in ("counter", "todo", "form", "browser", "chart"):
        package = ROOT / "tests" / "s3_ui" / name
        source = (package / "src" / "main.ct").read_text(encoding="utf-8")
        expected = "\n".join(line[4:] for line in source.splitlines() if line.startswith("//> "))
        actual = run("run", package, capture=True)
        if not expected or actual != expected:
            raise SystemExit(f"{name}: expected {expected!r}, got {actual!r}")
        print(f"PASS headless {name}: {actual}", flush=True)

    examples = ROOT / "packages" / "radish" / "examples"
    demos = (
        "doctor.ct", "multiple_windows.ct", "commands.ct", "filters.ct", "file_picker.ct",
        "reorder.ct", "navigation.ct", "dual_search.ct", "find_commands.ct", "inspector.ct",
        "preferences.ct", "unsaved_note.ct", "undo_notice.ct", "search-effects",
    )
    for demo in demos:
        run("test", examples / demo)
    with tempfile.TemporaryDirectory(prefix="radish-examples-") as work:
        starter = Path(work) / "plant_notes"
        run("new", "--radish", starter)
        run("test", "--offline", starter)
        executable = Path(work) / ("radish-starter" + EXE)
        run("build", "--offline", starter, "-o", executable)
        if not executable.is_file() or not (starter / "assets/greeting.txt").is_file():
            raise SystemExit("Radish starter is missing its build output or sample asset")
        print("PASS Radish starter offline build and headless test", flush=True)
        for source in sorted(examples.glob("*.ct")):
            run("build", source, "-o", Path(work) / (source.stem + EXE))
            print(f"PASS native build: {source.name}", flush=True)

        run("build", examples / "search-effects", "-o", Path(work) / ("search-effects" + EXE))
        print("PASS native build: search-effects", flush=True)

        harvest = examples / "harvest-sync"
        app = Path(work) / ("harvest-sync" + EXE)
        run("test", harvest)
        run("build", harvest, "-o", app)
        subprocess.run(
            [str(app), "--self-test"], cwd=ROOT, env=env, check=True, timeout=45,
        )


if __name__ == "__main__":
    main()

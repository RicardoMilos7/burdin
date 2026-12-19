#!/usr/bin/env python3
"""Real Carrot → browser WebAssembly conformance (issue #1530, spec/wasm-browser.md).

The separate check_wasm_browser.py validates the JS loader's raw C ABI.
This suite uses the actual Carrot compiler, not a C stand-in.
"""

import argparse
from functools import partial
from html.parser import HTMLParser
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import shutil
import sys
import tempfile
from threading import Thread

from check_wasm import (
    Case, FIXTURES as WASI_FIXTURES, PROGRAMS as WASI_PROGRAMS, ROOT, UNIT_TESTS as WASI_UNIT_TESTS, assert_marked_refusal,
    build, compare, describe, executable, parity_case, require, run, success, tests_summary,
)


FIXTURES = ROOT / "tests" / "wasm_browser_compiler"
TARGET = ("--target", "wasm32-unknown-unknown")
# There is no browser line-oriented stdin. The rest of the portable roster
# includes argv (supplied explicitly, not the ambient environment), stdout,
# stderr, exit, UTF-8, allocators, consts, generics, and build scripts.
PROGRAMS = tuple(item for item in WASI_PROGRAMS if item != "m24_stdlib/io_stdin_read_bytes.ct")
UNIT_TESTS = tuple(item for item in WASI_UNIT_TESTS if not item[0].startswith("wasm/"))


class QuietHandler(SimpleHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass


class BrowserResult(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.value = None
        self.open = False
        self.result = ""

    def handle_starttag(self, tag, attrs):
        info = dict(attrs)
        if tag == "pre" and info.get("id") == "carrot-result":
            self.value = info.get("data-state")
            self.open = True

    def handle_endtag(self, tag):
        if tag == "pre":
            self.open = False

    def handle_data(self, data):
        if self.open:
            self.result += data


def in_chromium(chromium, folder, script, expected, cwd, env):
    # A dedicated ephemeral loopback directory, not the source tree or the
    # user's files. A real HTTP origin allows ESM + fetch of the wasm module.
    page = folder / "index.html"
    page.write_text(
        f'''<!doctype html><meta charset="utf-8"><title>Carrot browser conformance</title>
<pre id="carrot-result" data-state="pending"></pre>
<script type="module">
const status = document.getElementById("carrot-result");
try {{
    const {{verify}} = await import("./{script}");
    status.textContent = await verify();
    status.dataset.state = "passed";
}} catch (error) {{
    status.textContent = String(error?.stack ?? error);
    status.dataset.state = "failed";
}}
</script>''',
        encoding="utf-8",
    )
    handler = partial(QuietHandler, directory=folder)
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        server.daemon_threads = True
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            url = f"http://127.0.0.1:{server.server_port}/index.html"
            with tempfile.TemporaryDirectory(prefix="chrome-profile-", dir=cwd) as profile:
                result = run(
                    [chromium, "--headless", "--disable-gpu", "--disable-background-networking", "--no-first-run",
                     "--no-proxy-server", f"--user-data-dir={profile}", "--dump-dom", "--virtual-time-budget=10000", url],
                    cwd=cwd, env=env,
                )
        finally:
            server.shutdown()
            thread.join()
    success(result)
    page_result = BrowserResult()
    page_result.feed(result.stdout.decode("utf-8"))
    require((page_result.value, page_result.result) == ("passed", expected),
            f"Chromium conformance result: {page_result.value} {page_result.result!r}\n{describe(result)}")


def keyboard_and_output_programs(carrot, node, profile, cwd, env):
    modules = []
    for i, relative in enumerate(PROGRAMS):
        case = parity_case(relative)
        native = cwd / f"native-{i}"
        artifact = cwd / f"browser-{i}.wasm"
        build(carrot, case, profile, native, (), cwd, env)
        compare(f"native {relative}", run([native, *case.args], cwd=cwd, env=env), case.expected)
        build(carrot, case, profile, artifact, TARGET, cwd, env)
        loader = artifact.with_suffix(".mjs")
        require(loader.is_file(), f"compiler did not emit {loader}")
        compare(f"browser/Node {relative}",
                run([node, "--", loader, artifact, *case.args], cwd=cwd, env=env), case.expected)
        modules.append(artifact)
    source = FIXTURES / "target_facts.ct"
    artifact = cwd / "facts.wasm"
    expected = (0, b"32-bit browser target\n", b"")
    build(carrot, Case(source, source), profile, artifact, TARGET, cwd, env)
    compare("browser target facts", run([node, "--", artifact.with_suffix(".mjs"), artifact], cwd=cwd, env=env), expected)
    modules.append(artifact)
    success(run([node, FIXTURES / "verify_modules.mjs", *modules], cwd=cwd, env=env))


def direct_cli_runs(carrot, profile, cwd, env):
    for relative in ("m09_stdlib/env_args.ct", "m09_stdlib/exit_code.ct", "m24_stdlib/io_stdout_write_bytes.ct"):
        case = parity_case(relative)
        result = run([carrot, "run", "--offline", *profile, *TARGET, case.target, "--", *case.args], cwd=cwd, env=env)
        compare(f"carrot run {relative}", result, case.expected)
    for relative, selection, count in UNIT_TESTS:
        path = ROOT / "tests" / relative
        tests_summary(carrot, path, selection, count, profile, (), cwd, env)
        tests_summary(carrot, path, selection, count, profile, TARGET, cwd, env)


def headless_hello(carrot, chromium, profile, cwd, env):
    folder = cwd / "hello-page"
    folder.mkdir()
    artifact = folder / "hello.wasm"
    build(carrot, parity_case("m01_hello/hello.ct"), profile, artifact, TARGET, cwd, env)
    script = "hello_browser.mjs"
    shutil.copyfile(FIXTURES / script, folder / script)
    in_chromium(chromium, folder, script, "browser compiler hello passed", cwd, env)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--carrot", default=os.environ.get("CARROT", ROOT / "target/ci/carrot"))
    parser.add_argument("--node", default=os.environ.get("CARROT_BROWSER_NODE", os.environ.get("NODE", "node")))
    parser.add_argument("--chromium", default=os.environ.get("CHROMIUM", "chromium"))
    parser.add_argument("--profile", choices=("debug", "release"), action="append", help="default: both")
    args = parser.parse_args()
    carrot = executable(args.carrot)
    node = executable(args.node)
    chromium = executable(args.chromium)
    env = dict(os.environ, CARROT_BROWSER_NODE=os.fspath(node), CARROT_JOBS=os.environ.get("CARROT_JOBS", "2"),
               CARROT_PACKAGES=os.environ.get("CARROT_PACKAGES", os.fspath(ROOT / "packages")), NO_COLOR="1")
    with tempfile.TemporaryDirectory(prefix="carrot-browser-") as temp:
        cwd = Path(temp).resolve()
        env["CARROT_TARGET_DIR"] = os.fspath(cwd / "target")
        env["CARROT_HOME"] = os.fspath(cwd / "carrot-home")
        for label in args.profile or ("debug", "release"):
            work = cwd / label
            work.mkdir()
            profile = ("--release",) if label == "release" else ()
            keyboard_and_output_programs(carrot, node, profile, work, env)
            direct_cli_runs(carrot, profile, work, env)
            headless_hello(carrot, chromium, profile, work, env)
            print(f"{label}: {len(PROGRAMS)} native/Node pairs, target facts and module validation, "
                  f"{len(UNIT_TESTS)} unit selections, CLI run, and real headless Chromium")
        paths = sorted((WASI_FIXTURES / "refusals").glob("*.ct")) + sorted((FIXTURES / "refusals").glob("*.ct"))
        for fixture in paths:
            assert_marked_refusal(carrot, fixture, cwd, env, target=TARGET)
        print(f"{len(paths)} browser capability refusals checked at exact source lines in check and build")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except RuntimeError as error:
        print(error, file=sys.stderr)
        sys.exit(1)

#!/usr/bin/env python3
"""Check the self-contained Carrot browser loader in Node, Chrome, and a Worker.

A freestanding C ABI peer isolates loader defects from compiler failures. The
separate compiler conformance lane builds and exercises real Carrot programs.
"""

import argparse
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
from threading import Event, Thread
from urllib.parse import parse_qs, urlsplit

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "tests" / "wasm_browser"
LOADER = ROOT / "crates" / "carrot_driver" / "src" / "templates" / "wasm_browser.mjs"
PAGE = """<!doctype html><meta charset="utf-8">
<title>Carrot browser host conformance</title>
<div id="host-value"></div><output id="result" data-status="pending">pending</output>
<script type="module">
import * as sdk from './demo.mjs';
import {testLoader} from './host_matrix.mjs';
const result = document.querySelector('#result');
try {
    const source = new URL('./demo.wasm', import.meta.url);
    const fetchFixture = new URL('./fetch.txt', import.meta.url);
    await testLoader(sdk, source, fetchFixture);
    const worker = new Worker(new URL('./worker.mjs', import.meta.url), {type:'module'});
    await new Promise((resolve, reject) => {
        worker.onmessage = ({data}) => data === 'loader ABI passed' ? resolve() : reject(new Error(data));
        worker.onerror = event => reject(new Error(event.message));
    });
    worker.terminate();
    result.dataset.status = 'passed';
    result.textContent = 'browser and Worker passed';
} catch (error) {
    result.dataset.status = 'failed';
    result.textContent = error.stack || String(error);
}
await fetch('/__result?' + new URLSearchParams({status: result.dataset.status, detail: result.textContent}));
</script>
"""
WORKER = """import * as sdk from './demo.mjs';
import {testLoader} from './host_matrix.mjs';
try {
    postMessage(await testLoader(sdk, new URL('./demo.wasm', import.meta.url), new URL('./fetch.txt', import.meta.url)));
} catch (error) { postMessage(error.stack || String(error)); }
"""
NODE = """import * as sdk from './demo.mjs';
import {testLoader} from './host_matrix.mjs';
import {readFile} from 'node:fs/promises';
const source = new URL('./demo.wasm', import.meta.url);
console.log(await testLoader(sdk, source));

// Check default sibling lookup, bytes input and strict import validation.
const defaultSession = await sdk.instantiate(undefined, {stdout() {}, stderr() {}});
if (defaultSession.run() !== 0) throw new Error('default sibling lookup failed');
defaultSession.dispose();
const bytes = new Uint8Array(await readFile(source));
const old = new TextEncoder().encode('carrot_host');
const bad = new TextEncoder().encode('unsafe_host');
for (let i = 0; i <= bytes.length - old.length; i++) {
    if (old.every((value, j) => bytes[i + j] === value)) bytes.set(bad, i);
}
try {
    await sdk.instantiate(bytes);
    throw new Error('unapproved import unexpectedly resolved');
} catch (error) {
    if (!String(error).includes('Unsupported Carrot Wasm import: unsafe_host.')) throw error;
}
"""

class QuietHandler(SimpleHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass

    def do_GET(self):  # noqa: N802 - standard library dispatch name
        url = urlsplit(self.path)
        if url.path != "/__result":
            super().do_GET()
            return
        self.server.result = parse_qs(url.query)
        self.send_response(204)
        self.end_headers()
        self.server.finished.set()


def executable(raw):
    resolved = shutil.which(os.fspath(raw)) if raw else None
    if not resolved:
        raise SystemExit(f"required executable not found: {raw!s}")
    return Path(resolved).resolve()


def run(argv, directory, accepted=(0,), timeout=90):
    completed = subprocess.run(argv, cwd=directory, capture_output=True, timeout=timeout, check=False)
    if completed.returncode not in accepted:
        raise SystemExit(
            f"{argv!r}: exit {completed.returncode}\n"
            f"{completed.stdout.decode(errors='replace')}\n{completed.stderr.decode(errors='replace')}"
        )
    return completed


def chromium_test(chromium, directory):
    # A local HTTP server serves only disposable files produced by this fixture.
    server = ThreadingHTTPServer(("127.0.0.1", 0), partial(QuietHandler, directory=directory))
    server.finished = Event()
    server.result = {}
    thread = Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        # --dump-dom can exit while external modules, Worker tasks or real
        # timers are active. Wait for the page's actual final assertion instead.
        log = directory / "chromium.log"
        with log.open("wb") as stream:
            browser = subprocess.Popen(
                [chromium, f"--user-data-dir={directory / 'profile'}", "--no-first-run",
                 "--disable-gpu", "--disable-background-networking", "--remote-debugging-port=0",
                 f"http://127.0.0.1:{server.server_port}/index.html"],
                cwd=directory, stdout=stream, stderr=stream,
            )
            try:
                finished = server.finished.wait(60)
            finally:
                browser.terminate()
                try:
                    browser.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    browser.kill()
                    browser.wait()
        if not finished:
            raise SystemExit(f"Chromium page/Worker check timed out:\n{log.read_text(errors='replace')}")
        if server.result.get("status") != ["passed"]:
            raise SystemExit(f"Chromium page/Worker check failed: {server.result.get('detail')}")
    finally:
        server.shutdown()
        thread.join()
        server.server_close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--node", default=os.environ.get("NODE", "node"))
    parser.add_argument("--chromium", default=os.environ.get("CHROMIUM", "chromium"))
    parser.add_argument("--clang", default=os.environ.get("CARROT_CC_WASM32_WASI", "clang"))
    parser.add_argument("--node-only", action="store_true", help="skip Chromium explicitly; CI must run both")
    args = parser.parse_args()
    node, clang = executable(args.node), executable(args.clang)
    chromium = None if args.node_only else executable(args.chromium)

    with tempfile.TemporaryDirectory(prefix="carrot-browser-host-") as name:
        work = Path(name)
        for file in ("host_matrix.mjs", "fetch.txt"):
            shutil.copyfile(FIXTURES / file, work / file)
        shutil.copyfile(LOADER, work / "demo.mjs")
        (work / "index.html").write_text(PAGE, encoding="utf-8")
        (work / "worker.mjs").write_text(WORKER, encoding="utf-8")
        (work / "node.mjs").write_text(NODE, encoding="utf-8")
        run([clang, "--target=wasm32-unknown-unknown", "-O2", "-Wall", "-Wextra", "-Werror",
             "-ffreestanding", "-nostdlib", "-Wl,--no-entry,--export-memory,--stack-first,--fatal-warnings",
             FIXTURES / "provider.c", "-o", work / "demo.wasm"], work)
        run([node, work / "node.mjs"], work)
        cli = run([node, "--", work / "demo.mjs", work / "demo.wasm", "argument 雪"], work, accepted=(17,))
        if (cli.stdout, cli.stderr) != ("Carrot 🌱\nargument 雪\n".encode(), b"\x00\xff\n"):
            raise SystemExit(f"incorrect Node CLI streams: {cli.stdout!r} {cli.stderr!r}")
        cli = run([node, "--", work / "demo.mjs", work / "demo.wasm", "--exit"], work, accepted=(25,))
        if cli.stdout != "Carrot 🌱\n".encode() or cli.stderr != b"\x00\xff\n":
            raise SystemExit("Node CLI did not preserve streams before guest exit")
        print("Browser host ABI: Node byte streams, JS calls, Promises, handles and CLI passed")
        if chromium:
            chromium_test(chromium, work)
            print("Browser host ABI: Chromium page and Worker (DOM, fetch, timers, JS calls) passed")


if __name__ == "__main__":
    main()

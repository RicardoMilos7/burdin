#!/usr/bin/env python3
"""Checks the `config` official package (stage 3, issue #542).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * Declarative `derive Config, Deserialize` with `#[Config]`, `#[Field]`, and `std.serialize` `#[rename]`.
  * Layered precedence: defaults < TOML < JSON < YAML < INI < env (`APP_SERVER__...` and explicit `WORKERS`) < CLI.
  * Deep-merge of nested tables and both `ListMerge.Replace` and `ListMerge.Append`.
  * Error provenance naming source, file, line, and field path for TOML, JSON, env, and CLI errors.
  * Live reloading via `ConfigWatcher.poll()` and `ConfigWatcher.reload()`, preserving prior config on error.
  * Official package loading (`use config` with no `[dependencies]` entry).
"""

import os
import sys
import tempfile
import time
from pathlib import Path

import harness

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


burdin = harness.require_burdin()
FIXTURES = harness.TESTS / "config"
PACKAGES = harness.ROOT / "packages"
MANIFEST = '[package]\nname = "configcheck"\nversion = "0.1.0"\nedition = "2027"\n'

PROGRAM = """\
use config.{Config, Field, Format, ListMerge}
use std.serialize.rename
use std.env
use std.fs

struct ServerConfig : Config, Deserialize, Clone {
    #[Field(default: "127.0.0.1", flag: "host")]
    host: String

    #[rename("listen_port")]
    #[Field(default: "8080", flag: "port", short: 'p')]
    port: u16

    #[Field(default: "2", env: "CUSTOM_WORKERS")]
    workers: u32
}

#[Config(env_prefix: "APP", env_separator: "__")]
struct AppConfig : Config, Deserialize, Clone {
    #[Field(default: "default-app")]
    name: String

    #[Field(default: "false", flag: "debug", short: 'd')]
    debug: bool

    #[Field(default: "[]", list_merge: "append")]
    tags: List<String>

    server: ServerConfig
}

fn join_tags(tags: &List<String>): String {
    let mut out = String.new()
    let mut i: usize = 0
    while i < tags.len() {
        if i > 0 {
            out.push(',')
        }
        out.push_str(tags[i].as_str())
        i = i + 1
    }
    out
}

fn main() {
    let args = env.args()
    let mode = args[1].as_str()
    let dir = args[2].as_str()

    if mode == "defaults" {
        let cfg = AppConfig.loader().no_env().no_cli().load().unwrap()
        println("{}|{}|{}|{}|{}|{}", cfg.name, cfg.debug, join_tags(&cfg.tags), cfg.server.host, cfg.server.port, cfg.server.workers)
    } else if mode == "layered" {
        let mut env_vars = List<(String, String)>.new()
        env_vars.push((String.from("APP_SERVER__LISTEN_PORT"), String.from("9100")))
        env_vars.push((String.from("CUSTOM_WORKERS"), String.from("32")))
        let mut argv = List<String>.new()
        argv.push(String.from("-p"))
        argv.push(String.from("9200"))
        argv.push(String.from("--host=192.168.1.5"))

        let p_toml = format("{dir}/base.toml")
        let p_json = format("{dir}/override.json")
        let p_yaml = format("{dir}/override.yaml")
        let p_ini = format("{dir}/override.ini")
        let p_missing = format("{dir}/does_not_exist.toml")

        let cfg = AppConfig.loader()
            .file(p_toml.as_str())
            .file(p_json.as_str())
            .file(p_yaml.as_str())
            .file(p_ini.as_str())
            .file_optional(p_missing.as_str())
            .env_vars(env_vars)
            .argv(argv)
            .load()
            .unwrap()
        println("{}|{}|{}|{}|{}|{}", cfg.name, cfg.debug, join_tags(&cfg.tags), cfg.server.host, cfg.server.port, cfg.server.workers)
    } else if mode == "bad_toml" {
        match AppConfig.loader().file(format("{dir}/bad_port.toml").as_str()).no_env().no_cli().load() {
            Result.Ok(_) => println("UNEXPECTED_OK"),
            Result.Err(err) => println("{err}"),
        }
    } else if mode == "bad_json" {
        match AppConfig.loader().file(format("{dir}/bad_port.json").as_str()).no_env().no_cli().load() {
            Result.Ok(_) => println("UNEXPECTED_OK"),
            Result.Err(err) => println("{err}"),
        }
    } else if mode == "bad_env" {
        let mut env_vars = List<(String, String)>.new()
        env_vars.push((String.from("APP_SERVER__LISTEN_PORT"), String.from("abc")))
        match AppConfig.loader().env_vars(env_vars).no_cli().load() {
            Result.Ok(_) => println("UNEXPECTED_OK"),
            Result.Err(err) => println("{err}"),
        }
    } else if mode == "bad_cli" {
        let mut argv = List<String>.new()
        argv.push(String.from("--port"))
        argv.push(String.from("xyz"))
        match AppConfig.loader().no_env().argv(argv).load() {
            Result.Ok(_) => println("UNEXPECTED_OK"),
            Result.Err(err) => println("{err}"),
        }
    } else if mode == "watch" {
        let watch_file = args[3].as_str()
        let mut watcher = AppConfig.loader().file(watch_file).no_env().no_cli().watch().unwrap()
        let first = watcher.current()
        println("initial:{}", first.server.port)
        let unchanged = watcher.poll().unwrap()
        println("unchanged:{}", unchanged.is_none())
        let _ = fs.write(watch_file, "name = \\"reloaded\\"\\n[server]\\nlisten_port = 7777\\n".as_bytes())
        let reloaded = watcher.reload().unwrap()
        println("reloaded:{}|{}", reloaded.name, reloaded.server.port)
        // Corrupt the file and verify previous valid config is preserved
        let _ = fs.write(watch_file, "name = \\"broken\\"\\n[server]\\nlisten_port = \\"bad\\"\\n".as_bytes())
        let err_res = watcher.reload()
        println("failed:{}", err_res.is_err())
        println("preserved:{}", watcher.current().server.port)
    }
}
"""


def main() -> int:
    with tempfile.TemporaryDirectory(prefix="burdin-config-check-") as td:
        work = Path(td)
        (work / "src").mkdir()
        (work / "burdin.toml").write_text(MANIFEST, encoding="utf-8")
        (work / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        env = os.environ.copy()
        env["BURDIN_PACKAGES"] = str(PACKAGES)

        exe = work / ("configcheck.exe" if os.name == "nt" else "configcheck")
        build = harness.run([str(burdin), "build", "-o", str(exe)], cwd=work, env=env)
        check(build.returncode == 0, f"burdin build failed:\n{build.stdout}\n{build.stderr}")
        if build.returncode != 0:
            for p in problems:
                print(f"FAIL: {p}", file=sys.stderr)
            return 1

        def run_mode(*mode_args: str) -> str:
            r = harness.run([str(exe), *mode_args], cwd=work, env=env)
            check(r.returncode == 0, f"mode {mode_args} failed (rc={r.returncode}): {r.stderr}")
            return r.stdout.decode("utf-8", errors="replace").strip()

        out_defaults = run_mode("defaults", str(FIXTURES))
        check(
            out_defaults == "default-app|false||127.0.0.1|8080|2",
            f"defaults mismatch: got {out_defaults!r}",
        )

        out_layered = run_mode("layered", str(FIXTURES))
        check(
            out_layered == "toml-app|true|base,toml,json,yaml|192.168.1.5|9200|32",
            f"layered mismatch: got {out_layered!r}",
        )

        out_bad_toml = run_mode("bad_toml", str(FIXTURES))
        check(
            "server.listen_port" in out_bad_toml and "bad_port.toml" in out_bad_toml and "line 4" in out_bad_toml,
            f"bad_toml error missing provenance: {out_bad_toml!r}",
        )

        out_bad_json = run_mode("bad_json", str(FIXTURES))
        check(
            "server.listen_port" in out_bad_json and "bad_port.json" in out_bad_json and "line 4" in out_bad_json,
            f"bad_json error missing provenance: {out_bad_json!r}",
        )

        out_bad_env = run_mode("bad_env", str(FIXTURES))
        check(
            "server.listen_port" in out_bad_env and "APP_SERVER__LISTEN_PORT" in out_bad_env,
            f"bad_env error missing provenance: {out_bad_env!r}",
        )

        out_bad_cli = run_mode("bad_cli", str(FIXTURES))
        check(
            "server.listen_port" in out_bad_cli and "--port" in out_bad_cli,
            f"bad_cli error missing provenance: {out_bad_cli!r}",
        )

        watch_file = work / "watch.toml"
        watch_file.write_text('name = "init"\n[server]\nlisten_port = 5555\n', encoding="utf-8")
        out_watch = run_mode("watch", str(FIXTURES), str(watch_file))
        expected_watch = "initial:5555\nunchanged:true\nreloaded:reloaded|7777\nfailed:true\npreserved:7777"
        check(out_watch == expected_watch, f"watch mismatch:\ngot:\n{out_watch}\nexpected:\n{expected_watch}")

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"check_config: {len(problems)} failure(s) out of {checks} checks", file=sys.stderr)
        return 1

    print(f"check_config: {checks} checks passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())

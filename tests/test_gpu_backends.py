#!/usr/bin/env python3
"""Exercise the Windows presentation preflight without a Windows SDK or a GPU."""
from contextlib import redirect_stdout
import io
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.dont_write_bytecode = True
import check_gpu_backends as backends


class MsvcPresentationTests(unittest.TestCase):
    scratch = Path("scratch")
    compiler = r"C:\Build Tools\VC\bin\cl.exe"
    path = r"C:\Build Tools\VC\bin"

    def check_skip(self, env, compiler, expected):
        output = io.StringIO()
        with patch.object(backends, "os", SimpleNamespace(name="nt")), \
             patch.object(backends.shutil, "which", return_value=compiler) as lookup, \
             patch.object(backends, "run") as run, redirect_stdout(output):
            backends.presentation(self.scratch, env, {"GL": "GL"})
        lookup.assert_called_once_with("cl.exe", path=self.path)
        run.assert_not_called()
        diagnostic = output.getvalue()
        self.assertIn("SKIP Windows presentation.c oracle", diagnostic)
        self.assertIn(expected, diagnostic)
        self.assertIn("Native Tools Command Prompt", diagnostic)
        self.assertIn("GPU backend matrix already ran", diagnostic)

    def test_plain_shell_with_cl_but_without_sdk_environment(self):
        self.check_skip({"PATH": self.path}, self.compiler, "missing INCLUDE, LIB")
        self.check_skip({"Path": self.path, "Include": " ; "}, self.compiler, "missing INCLUDE, LIB")

    def test_sdk_missing_only_lib(self):
        self.check_skip({"Path": self.path, "Include": r"C:\SDK\include"}, self.compiler, "missing LIB")

    def test_msvc_not_installed_or_not_on_path(self):
        self.check_skip({"PATH": self.path}, None, "cl.exe is not on PATH")

    def test_configured_shell_compiles_and_runs_the_requested_backend(self):
        env = {"Path": self.path, "Include": r"C:\SDK\include", "Lib": r"C:\SDK\lib"}
        with patch.object(backends, "os", SimpleNamespace(name="nt")), \
             patch.object(backends.shutil, "which", return_value=self.compiler), \
             patch.object(backends, "run", return_value="PASS") as run, redirect_stdout(io.StringIO()):
            backends.presentation(self.scratch, env, {"GL": "GL"})
        compile_call, run_call = run.call_args_list
        self.assertEqual(compile_call.args[0][:3], [self.compiler, "/nologo", "/std:c11"])
        self.assertEqual(compile_call.args[1], env)
        self.assertEqual(run_call.args[0][1], 4)  # GL
        self.assertEqual(run_call.args[1], env)

    def test_configured_shell_does_not_hide_a_real_compiler_failure(self):
        env = {"PATH": self.path, "INCLUDE": r"C:\SDK\include", "LIB": r"C:\SDK\lib"}
        with patch.object(backends, "os", SimpleNamespace(name="nt")), \
             patch.object(backends.shutil, "which", return_value=self.compiler), \
             patch.object(backends, "run", side_effect=AssertionError("real compiler failure")):
            with self.assertRaisesRegex(AssertionError, "real compiler failure"):
                backends.presentation(self.scratch, env, {"GL": "GL"})


if __name__ == "__main__":
    unittest.main()

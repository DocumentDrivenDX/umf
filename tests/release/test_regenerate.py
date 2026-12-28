# SPDX-License-Identifier: MIT OR Apache-2.0
"""Caller-visible contract tests for scripts/regenerate.py with stubbed subprocess calls."""
import contextlib
import importlib.util
import io
import types
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("regenerate", ROOT / "scripts" / "regenerate.py")
regenerate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(regenerate)

CHECKS = {name: check for name, _, check in regenerate.STEPS if check}
WRITES = [(name, write) for name, write, _ in regenerate.STEPS]


class StubSubprocess:
    def __init__(self, outcomes):
        self.outcomes = {tuple(command): returncode for command, returncode in outcomes.items()}
        self.calls = []

    def run(self, command, cwd=None):
        self.calls.append(list(command))
        return types.SimpleNamespace(returncode=self.outcomes.get(tuple(command), 0))


class RegenerateTests(unittest.TestCase):
    def setUp(self):
        self.original = regenerate.subprocess
        self.addCleanup(setattr, regenerate, "subprocess", self.original)

    def invoke(self, argv, outcomes=None):
        stub = StubSubprocess(outcomes or {})
        regenerate.subprocess = stub
        out, err = io.StringIO(), io.StringIO()
        code = None
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                regenerate.main(argv)
            except SystemExit as exit_:
                code = exit_.code
        return code, stub.calls, err.getvalue()

    def test_check_reports_every_stale_step_without_short_circuiting(self):
        outcomes = {tuple(CHECKS["saga package"]): 1, tuple(CHECKS["action plan identity"]): 1}
        code, calls, err = self.invoke(["--check"], outcomes)
        self.assertEqual(code, 1)
        self.assertEqual(len(calls), len(CHECKS))
        self.assertEqual(err, "::error::Stale generated files: saga package, action plan identity. Run: python3 scripts/regenerate.py\n")

    def test_check_passes_when_every_step_is_current(self):
        code, calls, err = self.invoke(["--check"])
        self.assertIsNone(code)
        self.assertEqual(len(calls), len(CHECKS))
        self.assertEqual(err, "")

    def test_write_mode_runs_in_order_and_stops_at_the_first_failure(self):
        names = [name for name, _ in WRITES]
        failing = names.index("codegen literals")
        code, calls, err = self.invoke([], {tuple(WRITES[failing][1]): 1})
        self.assertEqual(calls, [write for _, write in WRITES[: failing + 1]])
        self.assertIn(f"step '{names[failing]}' failed", str(code))

    def test_invalid_argv_prints_usage_and_runs_nothing(self):
        for argv in (["--force"], ["--check", "extra"], ["write"]):
            with self.subTest(argv=argv):
                code, calls, err = self.invoke(argv)
                self.assertIsNotNone(code)
                self.assertIn("usage", str(code))
                self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
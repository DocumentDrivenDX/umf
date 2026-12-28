# SPDX-License-Identifier: MIT OR Apache-2.0
"""The table head check runs inside the host process, starts no child and matches the CLI."""
import json
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

from umf_codegen import GenerationError, _native, verify_table_deployment

_CASES = Path(__file__).resolve().parents[3] / "fixtures/table-lifecycle/verify-deployment.cases.json"


def _bundles() -> list[dict]:
    cases = json.loads(_CASES.read_text(encoding="utf-8"))["cases"]
    return [case["input"]["request"]["bundle"] for case in cases]


def _bundle() -> dict:
    return _bundles()[0]


def _strict(value):
    if isinstance(value, dict):
        return {key: _strict(item) for key, item in value.items()}
    if isinstance(value, list):
        return [_strict(item) for item in value]
    return (type(value).__name__, value)


def _outcome(bundle):
    try:
        return "ok", _strict(verify_table_deployment(bundle))
    except Exception as error:
        return type(error).__name__, getattr(error, "code", None), getattr(error, "path", None), str(error)


def _cli_outcome(bundle):
    with patch.dict(_native._IN_PROCESS_OPERATIONS, clear=True):
        return _outcome(bundle)


class InProcessVerify(unittest.TestCase):
    def test_verifies_without_starting_a_process(self):
        bundle = _bundle()
        with patch.object(subprocess, "Popen", side_effect=AssertionError("child process started")):
            self.assertEqual(verify_table_deployment(bundle), bundle)

    def test_refusal_carries_the_core_code(self):
        bundle = {**_bundle(), "configurationDigest": "0" * 64}
        with self.assertRaises(GenerationError) as refused:
            verify_table_deployment(bundle)
        self.assertEqual(refused.exception.code, "TABLE_DEPLOYMENT_UNSUPPORTED")

    def test_deadline_expires_inside_the_native_call(self):
        bundle = _bundle()
        _native.preload()
        engine = _native._engine
        inside = []
        failures = []

        class Probe:
            def __init__(self, retained):
                self._retained = retained

            def execute_wire(self, wire, control):
                inside.append(True)
                try:
                    return self._retained.execute_wire(wire, control)
                except BaseException as error:
                    failures.append(error)
                    raise
                finally:
                    inside.pop()

            def __getattr__(self, name):
                return getattr(self._retained, name)

        real_now = _native._now_ms
        with (patch.object(engine, "_retained_resources", Probe(engine._retained_resources)),
              patch.object(_native, "_now_ms", lambda: 2**62 if inside else real_now()),
              self.assertRaises(GenerationError) as expired):
            verify_table_deployment(bundle)
        self.assertEqual(expired.exception.code, "GENERATION_TIMEOUT")
        self.assertEqual(getattr(expired.exception.__cause__, "code", None), "DEADLINE")
        self.assertEqual(len(failures), 1)

    def test_deadline_is_enforced_before_the_native_call(self):
        bundle = _bundle()
        _native.preload()
        engine = _native._engine
        entered = []

        class Probe:
            def __init__(self, retained):
                self._retained = retained

            def execute_wire(self, wire, control):
                entered.append(True)
                return self._retained.execute_wire(wire, control)

            def __getattr__(self, name):
                return getattr(self._retained, name)

        clock = [0.0]

        def advanced_clock():
            clock[0] += 1.0
            return clock[0]

        with (patch.object(engine, "_retained_resources", Probe(engine._retained_resources)),
              patch("time.monotonic", advanced_clock),
              self.assertRaises(GenerationError) as expired):
            verify_table_deployment(bundle, timeout_seconds=0.001)
        self.assertEqual(expired.exception.code, "GENERATION_TIMEOUT")
        self.assertEqual(getattr(expired.exception.__cause__, "code", None), "DEADLINE")
        self.assertEqual(entered, [])

    def test_unsupported_request_values_keep_the_core_exception(self):
        for bad in ({**_bundle(), 1: "x"}, {**_bundle(), "n": 2**60}, {**_bundle(), "t": (1,)}):
            with self.subTest(bad=list(bad)[-1]), self.assertRaises(ValueError) as raised:
                verify_table_deployment(bad)
            self.assertNotIsInstance(raised.exception, GenerationError)
            self.assertEqual(_outcome(bad), _cli_outcome(bad))


class CliParity(unittest.TestCase):
    def test_in_process_matches_the_cli(self):
        base = _bundles()[0]
        mutations = [{**base, "extra": 1}, {**base, "configurationDigest": "0" * 64},
                     {key: value for key, value in base.items() if key != "bundleDigest"},
                     {**base, "version": 3.0}, {**base, "nativeQualified": True},
                     {**base, "note": "\ud800"}, {**base, "n": 1.5}, {**base, "n": 2**60}, {**base, 1: "x"}]
        for bundle in [*_bundles(), *mutations]:
            with self.subTest(bundle=sorted(map(str, bundle))[:2]):
                self.assertEqual(_outcome(bundle), _cli_outcome(bundle))


class Preload(unittest.TestCase):
    def test_preload_loads_the_engine_once(self):
        _native.preload()
        engine = _native._engine
        self.assertIsNotNone(engine)
        _native.preload()
        self.assertIs(_native._engine, engine)
        self.assertEqual(verify_table_deployment(_bundle()), _bundle())

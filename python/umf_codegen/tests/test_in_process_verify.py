# SPDX-License-Identifier: MIT OR Apache-2.0
"""The table head check runs inside the host process and starts no child."""
import json
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

from umf_codegen import GenerationError, verify_table_deployment

_CASES = Path(__file__).resolve().parents[3] / "fixtures/table-lifecycle/verify-deployment.cases.json"


def _bundle() -> dict:
    return json.loads(_CASES.read_text(encoding="utf-8"))["cases"][0]["input"]["request"]["bundle"]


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

    def test_deadline_is_enforced(self):
        with self.assertRaises(GenerationError) as expired:
            verify_table_deployment(_bundle(), timeout_seconds=0.001)
        self.assertEqual(expired.exception.code, "GENERATION_TIMEOUT")

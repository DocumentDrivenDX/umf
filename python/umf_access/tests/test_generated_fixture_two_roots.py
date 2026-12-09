# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import subprocess
import sys
import hashlib
import tempfile
import unittest
from pathlib import Path

from prepare_generated_read_fixture import _write_source_sidecar


class GeneratedFixtureTwoRootTests(unittest.TestCase):
    def test_two_roots_is_restricted_to_explicit_v5_profile(self):
        script = Path(__file__).with_name("prepare_generated_read_fixture.py")
        result = subprocess.run(
            [
                sys.executable,
                str(script),
                "--profile",
                "v4",
                "--two-roots",
                "--artifact-only",
                "--output",
                "/private/tmp/fixture-two-roots-invalid-profile",
                "--weft-wheel",
                "/missing/wheel.whl",
                "--weft-source",
                "/missing/weft",
            ],
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("--two-roots is supported only with --profile v5", result.stderr)

    def test_fixture_source_sidecar_preserves_exact_issued_bytes(self):
        source_text = '{"id":"fixture","umf":"0.10.0"}'
        digest = hashlib.sha256(source_text.encode("utf-8")).hexdigest()
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            _write_source_sidecar(output, source_text, digest)
            self.assertEqual((output / "source.umf.json").read_bytes(), source_text.encode("utf-8"))
            with self.assertRaisesRegex(ValueError, "differs from the issued source digest"):
                _write_source_sidecar(output, source_text, "0" * 64)


if __name__ == "__main__":
    unittest.main()

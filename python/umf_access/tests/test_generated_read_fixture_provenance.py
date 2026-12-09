# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import hashlib
import tempfile
import unittest
from pathlib import Path

from prepare_generated_read_fixture import _inventory, _verify_generator_source_pins
from umf_access_generated_executor._canonical import canonical_json


class GeneratedReadFixtureProvenanceTests(unittest.TestCase):
    def test_source_inventory_digest_is_canonical_and_path_relative(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "Cargo.toml").write_text("[package]\nname='sample'\n")
            preimage, digest = _inventory(
                root,
                [root / "Cargo.toml"],
                version="weft.build-source-inventory/1",
            )
        self.assertEqual(preimage["files"][0]["path"], "Cargo.toml")
        self.assertEqual(digest, hashlib.sha256(canonical_json(preimage)).hexdigest())

    def test_manifest_source_digest_mismatch_refuses(self):
        manifest = {
            "generator": {"umfSourceDigest": "a" * 64, "weftSourceDigest": "b" * 64}
        }
        _verify_generator_source_pins(
            manifest, umf_digest="a" * 64, weft_digest="b" * 64
        )
        with self.assertRaisesRegex(ValueError, "differs from source inventory"):
            _verify_generator_source_pins(
                manifest, umf_digest="a" * 64, weft_digest="c" * 64
            )


if __name__ == "__main__":
    unittest.main()

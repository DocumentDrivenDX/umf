# SPDX-License-Identifier: MIT OR Apache-2.0
"""Prepared administration refuses untrusted bytes before native acquisition."""
import hashlib
import json
import unittest

from umf_access.lifecycle import (
    CatalogError,
    apply_prepared_table_migration,
    inspect_prepared_table_history,
)


class PreparedMigrationBoundaryTests(unittest.TestCase):
    def test_untrusted_or_unsupported_artifact_never_touches_connection(self):
        payload = json.dumps({
            "version": "umf.prepared-table-migrations/1", "issuer": "umf-access-build",
            "buildVersion": "fixture", "target": {"profile": "postgresql18", "major": 18},
            "plans": [], "seedPrograms": [],
        }).encode()
        cases = (
            (payload, hashlib.sha256(payload).hexdigest()),
            (payload, "0" * 64),
            (b'{"version":1,"version":2}', hashlib.sha256(b'{"version":1,"version":2}').hexdigest()),
        )
        for data, digest in cases:
            with self.subTest(digest=digest):
                with self.assertRaises(CatalogError):
                    apply_prepared_table_migration(
                        object(), data, trusted_artifact_digest=digest,
                        approved_digest="1" * 64, expected_head=None, person_roles=(),
                    )
                with self.assertRaises(CatalogError):
                    inspect_prepared_table_history(
                        object(), data, trusted_artifact_digest=digest,
                        expected_head="2" * 64, person_roles=(),
                    )

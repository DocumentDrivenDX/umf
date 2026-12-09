"""The generated data probe must observe repeatable-read, not RC, state."""

from __future__ import annotations

import unittest

from umf_access.lifecycle.catalog import CatalogError
from umf_access.lifecycle.head import _operation_head_steps


class GeneratedSnapshotProbeTests(unittest.TestCase):
    def test_operation_probe_accepts_repeatable_read_only_when_requested(self):
        source = {"configuration": {"schema": "board"}, "bundleDigest": "b" * 64}
        expected = {
            "nativeWitness": {
                "database": [1, "postgres"],
                "schema": [2, 10],
                "serverVersion": 180006,
            },
            "headRelationOid": 3,
            "generation": 4,
            "headDigest": "a" * 64,
            "planDigest": "c" * 64,
            "referenceDigest": "d" * 64,
        }
        steps = _operation_head_steps(source, expected, "alice_role", "repeatable read")
        first = next(steps)
        self.assertIn("pg_advisory_xact_lock_shared", first.statement)
        query = steps.send(None)
        self.assertIn("transaction_isolation", query.statement)
        with self.assertRaises(StopIteration) as completed:
            steps.send(
                (
                    "alice_role",
                    ["pg_catalog"],
                    180006,
                    "on",
                    "origin",
                    "UTF8",
                    "repeatable read",
                    1,
                    "postgres",
                    2,
                    10,
                    3,
                    4,
                    "a" * 64,
                    "c" * 64,
                )
            )
        self.assertEqual(completed.exception.value["observedPrincipal"], "alice_role")

    def test_repeatable_read_probe_does_not_admit_a_read_committed_lease(self):
        source = {"configuration": {"schema": "board"}, "bundleDigest": "b" * 64}
        expected = {
            "nativeWitness": {
                "database": [1, "postgres"],
                "schema": [2, 10],
                "serverVersion": 180006,
            },
            "headRelationOid": 3,
            "generation": 4,
            "headDigest": "a" * 64,
            "planDigest": "c" * 64,
            "referenceDigest": "d" * 64,
        }
        steps = _operation_head_steps(source, expected, "alice_role", "repeatable read")
        next(steps)
        steps.send(None)
        with self.assertRaisesRegex(CatalogError, "head-context-mismatch"):
            steps.send(
                (
                    "alice_role",
                    ["pg_catalog"],
                    180006,
                    "on",
                    "origin",
                    "UTF8",
                    "read committed",
                    1,
                    "postgres",
                    2,
                    10,
                    3,
                    4,
                    "a" * 64,
                    "c" * 64,
                )
            )


if __name__ == "__main__":
    unittest.main()

# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import unittest

from umf_access.unified.native_binding import _reason
from umf_access.unified.operation_values import reason_code


class _NativeFailure(Exception):
    def __init__(self, sqlstate: str, diagnostic: str = "private native diagnostic") -> None:
        self.sqlstate = sqlstate
        super().__init__(diagnostic)


class ConstraintViolationCodeTests(unittest.TestCase):
    def test_foreign_key_violation_reports_reference_missing(self):
        for classify in (reason_code, _reason):
            with self.subTest(classify=classify.__name__):
                self.assertEqual(classify(_NativeFailure("23503")), "REFERENCE_MISSING")

    def test_unique_and_primary_key_violations_remain_conflict(self):
        for classify in (reason_code, _reason):
            with self.subTest(classify=classify.__name__):
                self.assertEqual(classify(_NativeFailure("23505")), "CONFLICT")

    def test_classification_follows_the_diagnostic_through_wrapped_causes(self):
        for classify in (reason_code, _reason):
            with self.subTest(classify=classify.__name__):
                wrapped = RuntimeError("wrapped host failure")
                wrapped.__cause__ = _NativeFailure("23503")
                self.assertEqual(classify(wrapped), "REFERENCE_MISSING")

    def test_pgcode_carriers_are_classified_like_sqlstate(self):
        class _DriverFailure(Exception):
            pgcode = "23505"

            def __init__(self) -> None:
                super().__init__("private driver detail")

        self.assertEqual(reason_code(_DriverFailure()), "CONFLICT")
        self.assertEqual(_reason(_DriverFailure()), "CONFLICT")

    def test_unclassified_states_stay_busy_without_diagnostics(self):
        failure = _NativeFailure("XX000", "private server detail")
        for classify in (reason_code, _reason):
            with self.subTest(classify=classify.__name__):
                code = classify(failure)
                self.assertEqual(code, "BUSY")
                self.assertNotIn("private server detail", code)


if __name__ == "__main__":
    unittest.main()
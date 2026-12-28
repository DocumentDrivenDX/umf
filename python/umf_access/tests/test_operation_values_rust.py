# SPDX-License-Identifier: MIT OR Apache-2.0
import base64
import hashlib
import hmac
import json
import unittest

from umf import rust_operation_values
from umf_access.unified import SessionError
from umf_access.unified.operation_values import (
    bounded_size,
    canonical,
    digest,
    key_literal,
    loads,
    token_decode,
    token_encode,
)


class RustOperationValues(unittest.TestCase):
    def test_rust_native_result_carrier_classifier(self):
        classify = rust_operation_values.operation_native_result_classify
        for kind, token in [
            ('date','2000-02-29'),
            ('float','-1e-9999'),
            ('float-ieee754-binary64-hex','8000000000000000'),
        ]:
            with self.subTest(kind=kind,token=token):
                self.assertEqual(classify(kind,token),'accepted')
        self.assertEqual(classify('timestamp','2026-01-01T24:00:00.000000Z'),'candidate')
        for kind, token in [
            ('date','1900-02-29'),
            ('float','1e9999'),
            ('float-ieee754-binary64-hex','7ff0000000000000'),
        ]:
            with self.subTest(kind=kind,token=token):
                self.assertEqual(classify(kind,token),'refused')

    def test_key_literal_rust_dispatch_preserves_identity_and_custom_fallback(self):
        sentinel = object()
        for carrier, wrapped in [('string', 'string'), ('boolean', 'boolean')]:
            result = key_literal(sentinel, carrier)
            self.assertIs(result[wrapped], sentinel)
        self.assertIs(key_literal(sentinel, 'integer'), sentinel)
        lone_surrogate = '\ud800'
        self.assertIs(key_literal(sentinel, lone_surrogate), sentinel)
        with self.assertRaisesRegex(SessionError, 'native cursor key is absent'):
            key_literal(None, 'string')
        with self.assertRaisesRegex(SessionError, 'native cursor key is absent'):
            key_literal(None, lone_surrogate)

        class Marker(Exception): pass
        marker = Marker('comparison failed')

        class ExplodingEquality:
            called = False
            def __eq__(self, other):
                self.called = True
                raise marker

        custom = ExplodingEquality()
        with self.assertRaises(Marker) as raised:
            key_literal(sentinel, custom)
        self.assertIs(raised.exception, marker)
        self.assertTrue(custom.called)
        custom.called = False
        with self.assertRaisesRegex(SessionError, 'native cursor key is absent'):
            key_literal(None, custom)
        self.assertFalse(custom.called)

        class ExplodingTruth:
            def __bool__(self): raise marker
        class DeferredEquality:
            def __eq__(self, other): return ExplodingTruth()
        with self.assertRaises(Marker) as raised:
            key_literal(sentinel, DeferredEquality())
        self.assertIs(raised.exception, marker)

        class CustomString(str):
            def __eq__(self, other): raise marker
        with self.assertRaises(Marker) as raised:
            key_literal(sentinel, CustomString('string'))
        self.assertIs(raised.exception, marker)

    def test_profile_and_builtin_canonical_bytes_match_stdlib_oracle(self):
        self.assertEqual(
            rust_operation_values.operation_values_profile_version(),
            "umf-operation-values/0.1.0",
        )
        values = [
            None, True, 0, -(1 << 300), 1.0, -0.0, 1e-7, 1e20,
            {"雪": "\x01", "items": ["a", 2, False]},
            {"é": 1, "e": 2},
        ]
        for value in values:
            with self.subTest(value=repr(value)):
                expected = json.dumps(
                    value, ensure_ascii=False, sort_keys=True,
                    separators=(",", ":"), allow_nan=False,
                )
                self.assertEqual(canonical(value), expected)
                self.assertEqual(bounded_size(value), len(expected.encode("utf-8")))
                self.assertEqual(digest(value), hashlib.sha256(expected.encode()).hexdigest())

    def test_rust_strict_loads_preserves_input_object_order(self):
        raw = '{"z":1,"a":2,"array":[true,null]}'
        self.assertEqual(list(loads(raw)), ["z", "a", "array"])
        for key in ('$serde_json::private::Number', '\\u0024serde_json::private::Number'):
            source = '{"' + key + '":"12"}'
            self.assertEqual(canonical(loads(source)), '{"$serde_json::private::Number":"12"}')
        for invalid in (
            '{"a":1,"a":2}', '{"a":NaN}', '{"a":Infinity}',
            '{"a":-Infinity}', '{',
        ):
            with self.subTest(raw=invalid), self.assertRaises(SessionError):
                loads(invalid)

    def test_rust_cursor_matches_independent_hmac_and_base64_oracle(self):
        secret = b"x" * 32
        scope = {"operation": "page", "unicode": "雪"}
        after = [{"integerToken": "9007199254740993"}]
        payload = {"version": "umf.table-cursor/0.1", "scope": scope, "after": after}
        raw = json.dumps(payload, ensure_ascii=False, sort_keys=True, separators=(",", ":"))
        encoded = base64.urlsafe_b64encode(raw.encode()).rstrip(b"=").decode("ascii")
        expected = encoded + "." + hmac.new(secret, encoded.encode("ascii"), hashlib.sha256).hexdigest()
        actual = token_encode(secret, scope, after)
        self.assertEqual(actual, expected)
        self.assertEqual(token_decode(secret, actual), json.loads(raw))
        for invalid in ("", "raw-key", actual + ".extra", "x" * 16_385):
            with self.subTest(token=invalid[:16]), self.assertRaises(SessionError):
                token_decode(secret, invalid)
        with self.assertRaises(SessionError):
            token_decode(b"y" * 32, actual)

    def test_signed_noncanonical_cursor_preserves_scope_insertion_order(self):
        secret = b"order-preserving secret"
        raw = (
            '{"after":[],"scope":{"z":1,"a":2},'
            '"version":"umf.table-cursor/0.1"}'
        )
        encoded = base64.urlsafe_b64encode(raw.encode()).rstrip(b"=").decode("ascii")
        signature = hmac.new(secret, encoded.encode("ascii"), hashlib.sha256).hexdigest()
        decoded = token_decode(secret, encoded + "." + signature)
        self.assertEqual(list(decoded["scope"]), ["z", "a"])

    def test_rust_cursor_capacity_and_frame_bound(self):
        with self.assertRaisesRegex(SessionError, "cursor capacity exceeded"):
            token_encode(b"x" * 32, {}, [{"string": "x" * 16_384}])
        with self.assertRaisesRegex(SessionError, "native wire frame bound exceeded"):
            bounded_size([{("x" * 2000): "a"} for _ in range(5000)])

    def test_rust_bounded_size_refuses_unsupported_host_objects(self):
        class DictSubclass(dict):
            pass

        with self.assertRaisesRegex(SessionError, "invalid operation JSON"):
            bounded_size(DictSubclass(value="x"))
        nested = None
        for _ in range(129):
            nested = [nested]
        with self.assertRaisesRegex(SessionError, "native wire frame bound exceeded"):
            bounded_size(nested)
        with self.assertRaisesRegex(SessionError, "native wire frame bound exceeded"):
            bounded_size("x", -1)

    def test_bounded_size_accepts_arbitrary_precision_limits(self):
        self.assertEqual(bounded_size(None, 10 ** 100), 4)
        with self.assertRaisesRegex(SessionError, "native wire frame bound exceeded"):
            bounded_size(None, -(10 ** 100))


if __name__ == "__main__":
    unittest.main()


class NativeArgumentsLimitSource(unittest.TestCase):
    def program(self, **extra):
        return {
            'parameterSources': [
                {'id': 'p1', 'source': {'kind': 'input', 'parameter': 'id'}},
                {'id': 'p2', 'source': {'kind': 'limit'}},
            ],
            'dbapiParameterOrder': ['p1', 'p2'],
            'nativeInputs': [{'id': 'a'}],
            **extra,
        }

    def test_limit_source_binds_native_limit(self):
        from umf_access.unified.operation_values import native_arguments
        self.assertEqual(native_arguments(self.program(nativeLimit=26)), ('a', 26))

    def test_artifact_without_a_limit_source_is_unchanged(self):
        from umf_access.unified.operation_values import native_arguments
        program = self.program()
        program['parameterSources'] = program['parameterSources'][:1]
        program['dbapiParameterOrder'] = ['p1']
        self.assertEqual(native_arguments(program), ('a',))

    def test_limit_source_refuses_a_missing_or_malformed_native_limit(self):
        from umf_access.unified.operation_values import native_arguments
        for extra in ({}, {'nativeLimit': 0}, {'nativeLimit': -1}, {'nativeLimit': '5'}, {'nativeLimit': True}, {'nativeLimit': 1.5}):
            with self.subTest(extra=extra), self.assertRaises(SessionError) as raised:
                native_arguments(self.program(**extra))
            self.assertEqual(str(raised.exception), 'invalid operation JSON')

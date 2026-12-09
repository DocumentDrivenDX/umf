# SPDX-License-Identifier: MIT OR Apache-2.0
"""Pure, lease-free cursor admission for the native v5 connection seam."""

from __future__ import annotations

import sys
import time
import unittest
from pathlib import Path
from contextlib import asynccontextmanager
from unittest.mock import AsyncMock, patch

from umf_access.generated import (
    AllowedConnectionFieldProfile,
    GeneratedCursorScope,
    GeneratedConnectionRoute,
    GeneratedForwardConnectionRequest,
    GeneratedNativeTableBinding,
    GeneratedReadRequest,
)
from umf_access.unified import AsyncSession, GeneratedNativeError, SessionIdentity, SessionPolicy
from umf_access_generated_executor import ExecutionScope
from umf_access.unified.generated_connection import (
    _encode_connection_cursor,
    _json_value,
)
from umf_access.unified.generated_binding import _field_id
import hashlib
import json

_EXECUTOR_TESTS = (
    Path(__file__).resolve().parents[2] / "umf_access_generated_executor" / "tests"
)
sys.path.insert(0, str(_EXECUTOR_TESTS))
from test_forward_connection_v5 import _v5_artifact


class GeneratedNativeCursorPreflightTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self) -> None:
        self.identity = SessionIdentity("person", "alice")
        self.policy = SessionPolicy(
            {"alice": "board_person"}, {}, "plugin_demo", catalog_only=True
        )
        self.acquired: list[SessionIdentity] = []

        class NoLease:
            async def __aenter__(self):
                raise AssertionError("cursor preflight opened a lease")

            async def __aexit__(self, *_args):
                return None

        def factory(identity):
            self.acquired.append(identity)
            return NoLease()

        self.session = AsyncSession(factory, self.policy)
        manifest, files, trusted, self.target = _v5_artifact()
        from umf_access_generated_executor import prepare_generated

        self.executor = prepare_generated(manifest, files, trusted, self.target)
        self.admitted = self.executor.native_table
        algebra = __import__("json").loads(self.executor.read_algebra_json)
        self.root = algebra["roots"]["demo/Note"]
        field_outputs = {
            item["fieldId"]: item for item in self.root["forwardConnection"]["fieldOutputs"]
        }
        body = {
            "version": "umf.allowed-connection-fields/1",
            "scalarCodecProfile": "umf.scalar-codec-profile/test-v1",
            "fields": [
                {
                    "fieldId": field_id,
                    "sourceField": self.root["fields"][field_id]["sourceField"],
                    "output": field_outputs[field_id]["output"],
                    "scalar": field_outputs[field_id]["output"]["carrier"],
                    "nullable": field_outputs[field_id]["output"]["nullable"],
                }
                for field_id in sorted(field_outputs)
            ],
        }
        self.profile = AllowedConnectionFieldProfile.from_body(body)
        self.cursor_scope = GeneratedCursorScope(
            "test-app",
            "a" * 64,
            "b" * 64,
            "Query.notes",
            self.profile.digest,
        )
        self.reference = {"headDigest": "c" * 64, "referenceDigest": "d" * 64}
        self.binding = GeneratedNativeTableBinding.from_generated(
            self.session,
            self.admitted,
            self.reference,
            self.executor,
            cursor_secret=b"c" * 32,
            outcome_secret=b"o" * 32,
            target=self.target,
            connection_routes={
                "Query.notes": GeneratedConnectionRoute(
                    "demo", "Note", self.cursor_scope, self.profile
                )
            },
        )
        self.scope = ExecutionScope(
            object(),
            self.identity,
            "request-1",
            time.monotonic() + 30,
            "lease-1",
            api_digest="b" * 64,
            consistency="request-snapshot/1",
        )

    def request(self, *, after=None, first=1, fields=("demo/id",)):
        return GeneratedForwardConnectionRequest(
            "Query.notes", "demo", "Note", fields, None, first, after
        )

    def test_bad_tokens_refuse_before_any_native_lease(self):
        for token in ("x", "a" * 2_000_001, "%%." + "0" * 64):
            with self.subTest(token_prefix=token[:8]):
                with self.assertRaises(GeneratedNativeError) as raised:
                    self.binding.prepare_forward_connection(
                        self.request(after=token), identity=self.identity, scope=self.scope
                    )
                self.assertEqual(raised.exception.code, "INVALID_CURSOR")
        self.assertEqual(self.acquired, [])

    def test_authenticated_cursor_from_another_filter_is_invalid_cursor(self):
        secret = self.policy.cursor_secret(self.identity, b"c" * 32)
        token = _encode_connection_cursor(secret, "f" * 64, "edge-1")
        with self.assertRaises(GeneratedNativeError) as raised:
            self.binding.prepare_forward_connection(
                self.request(after=token), identity=self.identity, scope=self.scope
            )
        self.assertEqual(raised.exception.code, "INVALID_CURSOR")
        self.assertEqual(self.acquired, [])

    def test_scope_and_profile_are_explicit_and_immutable(self):
        scope = ExecutionScope(
            self.scope.application,
            self.identity,
            "request-2",
            time.monotonic() + 30,
            "lease-2",
            api_digest="e" * 64,
            consistency="request-snapshot/1",
        )
        with self.assertRaises(GeneratedNativeError) as raised:
            self.binding.prepare_forward_connection(
                self.request(), identity=self.identity, scope=scope
            )
        self.assertEqual(raised.exception.code, "INVALID")
        with self.assertRaises(TypeError):
            self.profile.body["new"] = True  # type: ignore[index]
        self.assertEqual(self.acquired, [])

    def test_route_registry_pins_operation_root_profile_and_cursor_before_leases(self):
        profile_fields = self.profile.body["fields"]
        id_profile = AllowedConnectionFieldProfile.from_body(
            {
                "version": "umf.allowed-connection-fields/1",
                "scalarCodecProfile": "umf.scalar-codec-profile/test-v1",
                "fields": [
                    _json_value(item)
                    for item in profile_fields
                    if item["fieldId"] == "demo/id"
                ],
            }
        )
        owner_profile = AllowedConnectionFieldProfile.from_body(
            {
                "version": "umf.allowed-connection-fields/1",
                "scalarCodecProfile": "umf.scalar-codec-profile/test-v1",
                "fields": [
                    _json_value(item)
                    for item in profile_fields
                    if item["fieldId"] == "demo/owner"
                ],
            }
        )
        route_a_scope = GeneratedCursorScope(
            "test-app", "a" * 64, "b" * 64, "Query.notesById", id_profile.digest
        )
        route_b_scope = GeneratedCursorScope(
            "test-app", "a" * 64, "b" * 64, "Query.notesByOwner", owner_profile.digest
        )
        registry_binding = GeneratedNativeTableBinding.from_generated(
            self.session,
            self.admitted,
            self.reference,
            self.executor,
            cursor_secret=b"c" * 32,
            outcome_secret=b"o" * 32,
            target=self.target,
            connection_routes={
                "Query.notesById": GeneratedConnectionRoute(
                    "demo", "Note", route_a_scope, id_profile
                ),
                "Query.notesByOwner": GeneratedConnectionRoute(
                    "demo", "Note", route_b_scope, owner_profile
                ),
            },
        )
        call_a = GeneratedForwardConnectionRequest(
            "Query.notesById", "demo", "Note", ("demo/id",), None, 1
        )
        call_b = GeneratedForwardConnectionRequest(
            "Query.notesByOwner", "demo", "Note", ("demo/owner",), None, 1
        )
        prepared_a = registry_binding.prepare_forward_connection(
            call_a, identity=self.identity, scope=self.scope
        )
        prepared_b = registry_binding.prepare_forward_connection(
            call_b, identity=self.identity, scope=self.scope
        )
        self.assertIs(prepared_a._route, registry_binding._connection_routes["Query.notesById"])
        self.assertIs(prepared_b._route, registry_binding._connection_routes["Query.notesByOwner"])
        self.assertNotEqual(prepared_a._context, prepared_b._context)
        secret = self.policy.cursor_secret(self.identity, b"c" * 32)
        cross_route_cursor = _encode_connection_cursor(
            secret,
            hashlib.sha256(
                __import__("umf_access_generated_executor").canonical_json(
                    _json_value(prepared_a._context)
                )
            ).hexdigest(),
            "edge-1",
        )
        with self.assertRaises(GeneratedNativeError) as raised:
            registry_binding.prepare_forward_connection(
                GeneratedForwardConnectionRequest(
                    "Query.notesByOwner", "demo", "Note", ("demo/owner",), None, 1,
                    cross_route_cursor,
                ),
                identity=self.identity,
                scope=self.scope,
            )
        self.assertEqual(raised.exception.code, "INVALID_CURSOR")
        with self.assertRaises(GeneratedNativeError) as raised:
            registry_binding.prepare_forward_connection(
                GeneratedForwardConnectionRequest(
                    "Query.notesById", "demo", "Other", ("demo/id",), None, 1
                ),
                identity=self.identity,
                scope=self.scope,
            )
        self.assertEqual(raised.exception.code, "INVALID")
        self.assertEqual(self.acquired, [])

    def test_cursor_context_survives_page_size_and_projection_changes(self):
        first = self.binding.prepare_forward_connection(
            self.request(first=1, fields=("demo/id",)),
            identity=self.identity,
            scope=self.scope,
        )
        context_json = json.dumps(
            _json_value(first._context),
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
        ).encode("utf-8")
        context_digest = hashlib.sha256(context_json).hexdigest()
        secret = self.policy.cursor_secret(self.identity, b"c" * 32)
        token = _encode_connection_cursor(secret, context_digest, "edge-1")
        next_page = self.binding.prepare_forward_connection(
            self.request(after=token, first=0, fields=("demo/owner",)),
            identity=self.identity,
            scope=self.scope,
        )
        self.assertEqual(next_page._call.after, "edge-1")
        self.assertEqual(next_page._call.first, 0)
        self.assertEqual(next_page._call.fields, ("demo/owner",))
        self.assertEqual(self.acquired, [])

    def test_issuance_objects_and_escaped_root_keys_are_nominal(self):
        with self.assertRaises(ValueError):
            AllowedConnectionFieldProfile(self.profile.body, self.profile.digest)
        from umf_access.generated import PreparedForwardConnection

        with self.assertRaises(ValueError):
            PreparedForwardConnection(
                binding=self.binding,
                scope=self.scope,
                identity=self.identity,
                route=GeneratedConnectionRoute(
                    "demo", "Note", self.cursor_scope, self.profile
                ),
                call=object(),
                bound=object(),
                context={},
            )
        self.assertEqual(
            _field_id({"module": "demo/sub~module", "element": "Note/Revision~"}),
            "demo~1sub~0module/Note~1Revision~0",
        )

    def test_cursor_key_limit_is_utf8_byte_based(self):
        secret = self.policy.cursor_secret(self.identity, b"c" * 32)
        token = _encode_connection_cursor(secret, "e" * 64, "é" * 65_536)
        self.assertIs(type(token), str)
        with self.assertRaises(GeneratedNativeError) as raised:
            _encode_connection_cursor(secret, "e" * 64, "é" * 65_537)
        self.assertEqual(raised.exception.code, "LIMIT_EXCEEDED")

    def test_prepared_call_snapshots_filter_values(self):
        from umf_access_generated_executor import GeneratedReadAtom

        predicate = next(
            identity
            for identity, item in self.root["predicates"].items()
            if item["fieldId"] == "demo/owner" and item["operator"] == "eq"
        )
        supplied = {"string": "alice"}
        where = GeneratedReadAtom(predicate, (supplied,))
        request = GeneratedForwardConnectionRequest(
            "Query.notes", "demo", "Note", ("demo/id",), where, 1
        )
        prepared = self.binding.prepare_forward_connection(
            request, identity=self.identity, scope=self.scope
        )
        supplied["string"] = "mallory"
        self.assertEqual(prepared._call.where.values[0]["string"], "alice")
        self.assertIn("alice", prepared._bound.parameters)
        self.assertNotIn("mallory", prepared._bound.parameters)

    async def test_held_request_executes_forward_and_prior_on_same_data_lease(self):
        prepared = self.binding.prepare_forward_connection(
            self.request(first=1), identity=self.identity, scope=self.scope
        )
        bound = prepared._bound

        class Result:
            def __init__(self):
                self.description = None
                self.rows = []

            async def execute(self, statement, parameters):
                if statement == bound.sql:
                    self.description = [
                        ("__weft_ordinal", 20),
                        (bound.key_output["name"], bound.key_output["oid"]),
                        (bound.outputs[0]["name"], bound.outputs[0]["oid"]),
                    ]
                    self.rows = [(1, "a", "Alpha"), (2, "b", "Beta")]
                else:
                    self.description = [(bound.previous_output["name"], bound.previous_output["oid"])]
                    self.rows = [(True,)]

            async def fetchall(self):
                return self.rows

        result = Result()

        class DataSession:
            def __init__(self):
                self.native_handles = []

            @asynccontextmanager
            async def control_cursor(self, native):
                self.native_handles.append(native)
                yield result

        held = object.__new__(GeneratedReadRequest)
        held._binding = self.binding
        held._data_session = DataSession()
        held._identity = self.identity
        held._scope = self.scope
        held._probe = object()
        held._guard = object()
        held._data = object()
        held._authority = {}
        held._guard_settings = {}
        held._data_settings = {}
        held._active = True
        held._failed = False
        held._failure = None
        import asyncio

        held._lock = asyncio.Lock()
        held._tasks = set()
        held._current_guard = AsyncMock(return_value={})
        held._deadline = AsyncMock(return_value=None)
        with patch(
            "umf_access.unified.generated_binding._request_settings",
            new=AsyncMock(return_value={}),
        ):
            frame = await held.execute_forward_connection(prepared)
        self.assertTrue(frame["pageInfo"]["hasNextPage"])
        self.assertTrue(frame["pageInfo"]["hasPreviousPage"])
        self.assertEqual(len(frame["edges"]), 1)
        self.assertEqual(
            frame["edges"][0]["node"]["key"],
            {"keyId": "primary", "components": [{"string": "a"}]},
        )
        self.assertEqual(
            frame["edges"][0]["node"]["fields"], {"demo/id": {"string": "Alpha"}}
        )
        self.assertEqual(len(held._data_session.native_handles), 2)
        self.assertIs(
            held._data_session.native_handles[0], held._data_session.native_handles[1]
        )
        self.assertEqual(held._current_guard.await_count, 3)


if __name__ == "__main__":
    unittest.main()

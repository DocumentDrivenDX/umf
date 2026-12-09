# SPDX-License-Identifier: MIT OR Apache-2.0
"""Joined native reads refuse unsupported authority before acquiring a lease."""
from __future__ import annotations

import hashlib
import json
import time
import unittest
from dataclasses import replace
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

from umf_access.unified.generated_binding import GeneratedNativeTableBinding
from umf_access.unified.generated_join import _owned_joined_response, execute_joined_read
from umf_access.unified.session_policy import GeneratedNativeError, SessionIdentity
from umf_access_generated_executor import (
    ExecutionScope,
    GeneratedFiles,
    GeneratedJoinedAtom,
    GeneratedJoinedField,
    GeneratedJoinedOrder,
    GeneratedJoinedReadCall,
    GeneratedManifest,
    TargetBinding,
    TrustedArtifactRef,
    prepare_generated,
)


_V8_FIXTURE = (
    Path(__file__).resolve().parents[3]
    / "python"
    / "umf_access_generated_executor"
    / "tests"
    / "fixtures"
    / "generated_read_algebra_v8_genuine"
    / "root-positive"
)


def _genuine_bound_join():
    artifact = _V8_FIXTURE / "artifact"
    manifest = GeneratedManifest.from_json((artifact / "manifest.json").read_bytes())
    files = GeneratedFiles.from_mapping({
        "algebra/read.json": (artifact / "algebra" / "read.json").read_bytes(),
        "native/native-table-source.json": (
            artifact / "native" / "native-table-source.json"
        ).read_bytes(),
    })
    receipt = json.loads((_V8_FIXTURE / "receipt.json").read_bytes())
    trust = json.loads((_V8_FIXTURE / "trusted-artifact.json").read_bytes())
    target_value = json.loads((_V8_FIXTURE / "target.json").read_bytes())
    target = TargetBinding(
        target_value["id"], target_value["profile"], target_value["version"],
        target_value["bindingDigest"],
    )
    trusted = TrustedArtifactRef(
        trust["artifactId"], trust["artifactDigest"], trust["receiptDigest"],
        receipt["payloadDigest"], trust["sourceDigest"], trust["targetBindingDigest"],
        tuple(tuple(item) for item in trust["inventory"]), trust["issuer"], trust["buildId"],
    )
    executor = prepare_generated(manifest, files, trusted, target)
    algebra = json.loads(executor.read_algebra_json)
    descriptor = algebra["roots"]["demo/Task"]["requiredInnerJoins"]["relationships"][
        "demo/TaskNote"
    ]
    predicate_id = next(
        identity for identity, value in descriptor["predicates"]["root"].items()
        if value["fieldId"] == "demo/taskValue" and value["operator"] == "eq"
    )
    order_id = next(
        identity for identity, value in descriptor["orders"]["target"].items()
        if value["fieldId"] == "demo/payload" and value["direction"] == "asc"
    )
    call = GeneratedJoinedReadCall(
        "demo", "Task", "demo", "TaskNote",
        (GeneratedJoinedField("demo", "Task", "demo/taskValue"),
         GeneratedJoinedField("demo", "Note", "demo/payload")),
        GeneratedJoinedAtom("demo", "Task", predicate_id, ({"string": "task-value-a"},)),
        (GeneratedJoinedOrder("demo", "Note", order_id),), 17,
    )
    return executor, call, executor.prepare_joined_read(call)


def _frame_for_bound(executor, call, bound):
    trusted = executor.trusted_artifact
    return {
        "version": "umf.generated-read-result/3",
        "artifactId": trusted.artifact_id,
        "artifactDigest": trusted.artifact_digest,
        "receiptDigest": trusted.receipt_digest,
        "sourceDigest": bound.source_digest,
        "targetBindingDigest": bound.target_digest,
        "algebraDigest": hashlib.sha256(executor.read_algebra_json).hexdigest(),
        "root": {"module": call.root_module, "record": call.root_record},
        "relationship": {"module": call.relationship_module, "id": call.relationship_id},
        "callDigest": bound.call_digest,
        "selection": [
            {
                "owner": output["owner"], "fieldId": field.field_id,
                "ordinal": output["ordinal"],
                "output": {
                    key: output[key]
                    for key in ("name", "carrier", "nullable", "nativeType", "oid", "valueCodec")
                },
            }
            for field, output in zip(bound.selection, bound.outputs, strict=True)
        ],
        "rows": [[1, {"string": "task-value-a"}, {"string": "note-a"}]],
    }


class GeneratedJoinNativeAdmissionTests(unittest.IsolatedAsyncioTestCase):
    def test_owned_response_thaws_genuine_frozen_bound_outputs_and_revalidates(self):
        executor, call, bound = _genuine_bound_join()
        frame = _frame_for_bound(executor, call, bound)
        self.assertNotIsInstance(bound.outputs[0]["owner"], dict)
        self.assertNotIsInstance(bound.outputs[0]["valueCodec"], dict)

        response = _owned_joined_response(bound.source_digest, frame)
        self.assertTrue(executor.validate_joined_result(call, response))
        table = response["table"]
        self.assertIs(type(table), dict)
        self.assertIs(type(table["selection"]), list)
        self.assertIs(type(table["selection"][0]["output"]["valueCodec"]), dict)
        self.assertIs(type(table["selection"][0]["output"]["valueCodec"]["steps"]), list)
        table["selection"][0]["owner"]["record"] = "Note"
        table["rows"][0][1]["string"] = "changed"
        self.assertEqual(bound.outputs[0]["owner"]["record"], "Task")
        self.assertEqual(frame["rows"][0][1]["string"], "task-value-a")

    def test_owned_response_keeps_the_public_eight_megabyte_budget(self):
        # Generic codec capacity probe only; this isn't a semantically valid native frame.
        response = _owned_joined_response(
            "a" * 64, {"probe": "x" * (8 * 1024 * 1024 - 1024)}
        )
        self.assertGreater(len(response["table"]["probe"]), 8 * 1024 * 1024 - 1100)
        with self.assertRaises(GeneratedNativeError) as caught:
            _owned_joined_response(
                "a" * 64, {"probe": "x" * (8 * 1024 * 1024 + 1)}
            )
        self.assertEqual(caught.exception.code, "LIMIT_EXCEEDED")

    def test_owned_response_allows_over_250k_nodes_within_byte_limit(self):
        # The old canonical_json node budget was narrower than this public result codec.
        frame = {"probe": [[None] for _ in range(130_000)]}
        response = _owned_joined_response("a" * 64, frame)
        self.assertEqual(len(response["table"]["probe"]), 130_000)

    async def test_invalid_authority_never_reaches_policy_executor_or_native_lease(self):
        identity = SessionIdentity("person", "alice")
        scope = ExecutionScope(object(), identity, "join", time.monotonic() + 30, "lease")
        call = GeneratedJoinedReadCall("demo", "Task", "demo", "TaskNote", None, None, (), None)
        session = Mock()
        executor = Mock()
        binding = SimpleNamespace(
            read_profile="weft.generated-read-algebra/8", schema="a" * 64,
            _session=session, _executor=executor,
            _error_code=GeneratedNativeTableBinding._error_code,
        )
        for profile, actual_call, actual_scope in (
            ("weft.generated-read-algebra/7", call, scope),
            (binding.read_profile, object(), scope),
            (binding.read_profile, call, replace(scope, principal=SessionIdentity("person", "mallory"))),
            (binding.read_profile, call, replace(scope, consistency="request-snapshot/1")),
            (binding.read_profile, call, replace(scope, deadline_monotonic=time.monotonic() - 1)),
        ):
            with self.subTest(profile=profile, call=actual_call, scope=actual_scope):
                binding.read_profile = profile
                result = await execute_joined_read(binding, actual_call, identity=identity, scope=actual_scope)
                self.assertEqual(result, {"schema": binding.schema, "error": {"code": "UNSUPPORTED"}})
                self.assertEqual(session.mock_calls, [])
                self.assertEqual(executor.mock_calls, [])

    async def test_untrusted_issuer_output_is_schema_mismatch_before_native_lease(self):
        identity = SessionIdentity("person", "alice")
        scope = ExecutionScope(object(), identity, "join", time.monotonic() + 30, "lease")
        call = GeneratedJoinedReadCall("demo", "Task", "demo", "TaskNote", None, None, (), None)
        session = Mock()
        executor = Mock()
        executor.bind_joined_read.return_value = object()
        binding = SimpleNamespace(
            read_profile="weft.generated-read-algebra/8", schema="a" * 64,
            _session=session, _executor=executor,
            _error_code=GeneratedNativeTableBinding._error_code,
        )
        result = await execute_joined_read(binding, call, identity=identity, scope=scope)
        self.assertEqual(result, {"schema": binding.schema, "error": {"code": "SCHEMA_MISMATCH"}})
        session.open.assert_not_called()

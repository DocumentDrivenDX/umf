# SPDX-License-Identifier: MIT OR Apache-2.0
from __future__ import annotations

import unittest
import json
from pathlib import Path
from types import SimpleNamespace
from datetime import date, datetime, timezone
from decimal import Decimal, localcontext
from uuid import UUID
from unittest.mock import patch

from umf_access_generated_executor._manifest import validate_manifest_shape
from umf_access_generated_executor._errors import GeneratedExecutionError
from umf_access_generated_executor._values import (
    GeneratedJoinedAnd,
    GeneratedJoinedAtom,
    GeneratedJoinedField,
    GeneratedJoinedNot,
    GeneratedJoinedOrder,
    GeneratedJoinedReadCall,
    GeneratedJoinedReadResult,
    GeneratedFiles,
    GeneratedManifest,
    TargetBinding,
)
from umf_access_generated_executor._joined_read import prepare_joined_read, validate_joined_result
from umf_access_generated_executor._result_values import decode_result_literal, fits_native_type
from umf_access_generated_executor._codec import run_issued_result_codec
from umf_access_generated_executor._canonical import thaw_json


class GeneratedJoinedReadValueTests(unittest.TestCase):
    def test_joined_call_binds_only_issued_fragments_and_owner_scoped_values(self):
        fixture_dir = Path(__file__).parents[2] / "umf_access" / "tests" / "fixtures" / "generated-join8-positive"
        algebra = json.loads((fixture_dir / "generated-read-algebra-v8.json").read_text(encoding="utf-8"))
        descriptor = algebra["roots"]["demo/Task"]["requiredInnerJoins"]["relationships"]["demo/TaskNote"]
        root = algebra["roots"]["demo/Task"]
        manifest = GeneratedManifest.from_json(b'{"artifactDigest":"' + b"a" * 64 + b'","artifactId":"join8"}')
        files = GeneratedFiles.from_mapping({"algebra/read.json": b"{}"})
        target = TargetBinding("postgresql18", "pg18/1", "18", "b" * 64)
        call = GeneratedJoinedReadCall(
            "demo", "Task", "demo", "TaskNote",
            (GeneratedJoinedField("demo", "Task", "demo/taskId"), GeneratedJoinedField("demo", "Note", "demo/id")),
            GeneratedJoinedAtom("demo", "Task", next(key for key, value in descriptor["predicates"]["root"].items() if value["operator"] == "eq" and value["fieldId"] == "demo/taskOwner"), ({"string": "alice"},)),
            (GeneratedJoinedOrder("demo", "Note", next(key for key, value in descriptor["orders"]["target"].items() if value["fieldId"] == "demo/id" and value["direction"] == "asc")),),
            17,
        )
        with patch("umf_access_generated_executor._joined_read._descriptor", return_value=(algebra, "demo/Task", root, descriptor)):
            bound = prepare_joined_read(call, manifest, files, target, object())
        self.assertIn(descriptor["joinSql"], bound.sql)
        tie_id = descriptor["statement"]["rootKeyTieOrder"][0]
        self.assertIn(descriptor["orders"]["root"][tie_id]["sql"], bound.sql)
        self.assertEqual(bound.parameters, ("alice", 17))
        self.assertEqual([item["ordinal"] for item in bound.outputs], [0, 1])
        self.assertEqual(bound.row_limit, 17)
        default_call = GeneratedJoinedReadCall("demo", "Task", "demo", "TaskNote", None, None, (), None)
        with patch("umf_access_generated_executor._joined_read._descriptor", return_value=(algebra, "demo/Task", root, descriptor)):
            default_bound = prepare_joined_read(default_call, manifest, files, target, object())
        self.assertIsNone(default_call.limit)
        self.assertEqual(default_bound.row_limit, 1000)
        self.assertEqual(default_bound.fetch_limit, 1001)
        self.assertTrue(default_bound.overflow_check)
        self.assertEqual(default_bound.parameters, (1001,))

        frame = {
            "version": "umf.generated-read-result/3",
            "artifactId": "join8",
            "artifactDigest": "a" * 64,
            "receiptDigest": "c" * 64,
            "sourceDigest": bound.source_digest,
            "targetBindingDigest": target.binding_digest,
            "algebraDigest": __import__("hashlib").sha256(b"{}").hexdigest(),
            "root": {"module": "demo", "record": "Task"},
            "relationship": {"module": "demo", "id": "TaskNote"},
            "callDigest": bound.call_digest,
            "selection": [
                {"owner": output["owner"], "fieldId": field.field_id, "ordinal": output["ordinal"], "output": {key: output[key] for key in ("name", "carrier", "nullable", "nativeType", "oid", "valueCodec")}}
                for field, output in zip(bound.selection, bound.outputs, strict=True)
            ],
            "rows": [[1, {"string": "task-1"}, {"string": "note-1"}]],
        }
        trusted = SimpleNamespace(receipt_digest="c" * 64)
        response = {"schema": bound.source_digest, "table": frame}
        with patch("umf_access_generated_executor._joined_read._descriptor", return_value=(algebra, "demo/Task", root, descriptor)):
            self.assertTrue(validate_joined_result(call, response, manifest, files, target, object(), trusted))
            self.assertFalse(validate_joined_result(call, frame, manifest, files, target, object(), trusted))
            frozen_frame = GeneratedJoinedReadResult.from_mapping(frame)
            self.assertTrue(validate_joined_result(call, {"schema": bound.source_digest, "table": frozen_frame.to_mapping()}, manifest, files, target, object(), trusted))
            json_frame = GeneratedJoinedReadResult.from_json(json.dumps(thaw_json(frame)))
            self.assertTrue(validate_joined_result(call, {"schema": bound.source_digest, "table": json_frame.to_mapping()}, manifest, files, target, object(), trusted))
            invalid = {**frame, "rows": [[1, {"integerToken": "1"}, {"string": "note-1"}]]}
            self.assertFalse(validate_joined_result(call, invalid, manifest, files, target, object(), trusted))
            self.assertFalse(validate_joined_result(
                call,
                {"schema": bound.source_digest, "error": {"code": "INVALID", "large": "x" * (8 * 1024 * 1024 + 1)}},
                manifest, files, target, object(), trusted,
            ))
            deep_error: dict[str, object] = {"code": "INVALID"}
            deep_cursor = deep_error
            for _ in range(130):
                nested: dict[str, object] = {}
                deep_cursor["nested"] = nested
                deep_cursor = nested
            self.assertFalse(validate_joined_result(
                call,
                {"schema": bound.source_digest, "error": deep_error},
                manifest, files, target, object(), trusted,
            ))

            large_call = GeneratedJoinedReadCall(
                call.root_module, call.root_record, call.relationship_module, call.relationship_id,
                call.selection, call.where, call.orders, 1000,
            )
            large_bound = prepare_joined_read(large_call, manifest, files, target, object())
            large_frame = thaw_json(frame)
            large_frame["callDigest"] = large_bound.call_digest
            large_frame["rows"] = [[ordinal, {"string": "r" * 1200}, {"string": "n" * 1200}] for ordinal in range(1, 1001)]
            large_raw = json.dumps(large_frame, separators=(",", ":"))
            self.assertGreater(len(large_raw.encode("utf-8")), 1024 * 1024)
            large_result = GeneratedJoinedReadResult.from_json(large_raw)
            self.assertTrue(validate_joined_result(large_call, {"schema": large_bound.source_digest, "table": large_result.to_mapping()}, manifest, files, target, object(), trusted))

            default_call = GeneratedJoinedReadCall("demo", "Task", "demo", "TaskNote", None, None, (), None)
            default_bound = prepare_joined_read(default_call, manifest, files, target, object())
            default_frame = dict(frame)
            default_frame["callDigest"] = default_bound.call_digest
            default_frame["selection"] = [
                {"owner": output["owner"], "fieldId": field.field_id, "ordinal": output["ordinal"], "output": {key: output[key] for key in ("name", "carrier", "nullable", "nativeType", "oid", "valueCodec")}}
                for field, output in zip(default_bound.selection, default_bound.outputs, strict=True)
            ]
            default_frame["rows"] = [[ordinal, *([{"string": "x"}] * len(default_bound.outputs))] for ordinal in range(1, 1002)]
            self.assertFalse(validate_joined_result(default_call, {"schema": default_bound.source_digest, "table": default_frame}, manifest, files, target, object(), trusted))
        with self.assertRaises(ValueError):
            GeneratedJoinedReadResult.from_json(b'{"x":"' + b"x" * (8 * 1024 * 1024) + b'"}')

    def test_same_authored_field_name_binds_two_owner_scoped_fields_and_predicates(self):
        fixture_dir = Path(__file__).parents[2] / "umf_access" / "tests" / "fixtures" / "generated-join8-same-name-fields"
        algebra = json.loads((fixture_dir / "generated-read-algebra-v8.json").read_text(encoding="utf-8"))
        root = algebra["roots"]["demo/Task"]
        descriptor = root["requiredInnerJoins"]["relationships"]["demo/TaskNote"]
        root_predicate = next(key for key, value in descriptor["predicates"]["root"].items() if value["fieldId"] == "demo/taskValue" and value["operator"] == "eq")
        target_predicate = next(key for key, value in descriptor["predicates"]["target"].items() if value["fieldId"] == "demo/payload" and value["operator"] == "eq")
        call = GeneratedJoinedReadCall(
            "demo", "Task", "demo", "TaskNote",
            (GeneratedJoinedField("demo", "Task", "demo/taskValue"), GeneratedJoinedField("demo", "Note", "demo/payload")),
            GeneratedJoinedAnd((GeneratedJoinedAtom("demo", "Task", root_predicate, ({"string": "root-value"},)), GeneratedJoinedAtom("demo", "Note", target_predicate, ({"string": "target-value"},)))),
            (), 5,
        )
        manifest = GeneratedManifest.from_json(b'{"artifactDigest":"' + b"a" * 64 + b'","artifactId":"join8"}')
        files = GeneratedFiles.from_mapping({"algebra/read.json": b"{}"})
        target = TargetBinding("postgresql18", "pg18/1", "18", "b" * 64)
        with patch("umf_access_generated_executor._joined_read._descriptor", return_value=(algebra, "demo/Task", root, descriptor)):
            bound = prepare_joined_read(call, manifest, files, target, object())
        self.assertEqual([output["sourceField"]["element"] for output in bound.outputs], ["taskValue", "payload"])
        self.assertEqual([output["owner"]["record"] for output in bound.outputs], ["Task", "Note"])
        self.assertEqual([item["nativeColumn"] for item in descriptor["fields"] if item["sourceField"]["element"] in {"taskValue", "payload"}], ["task_value", "payload"])
        self.assertEqual(bound.parameters, ("root-value", "target-value", 5))

    def test_shared_typed_result_decoder_and_physical_bounds(self):
        self.assertIs(decode_result_literal({"boolean": True}, {"carrier": "boolean", "nullable": False}), True)
        self.assertEqual(decode_result_literal({"integerToken": "32767"}, {"carrier": "integer", "nullable": False}), 32767)
        self.assertTrue(fits_native_type(32767, {"kind": "int2"}))
        self.assertFalse(fits_native_type(32768, {"kind": "int2"}))
        self.assertEqual(decode_result_literal({"string": "x"}, {"carrier": "string", "nullable": False}), "x")
        self.assertIsNone(decode_result_literal(None, {"carrier": "string", "nullable": True}))
        with self.assertRaises(GeneratedExecutionError):
            decode_result_literal(None, {"carrier": "string", "nullable": False})
        self.assertEqual(decode_result_literal({"date": "2026-11-05"}, {"carrier": "date", "nullable": False}), date(2026, 11, 5))
        self.assertEqual(decode_result_literal({"timestamp": "2026-11-05T16:20:30.123456Z"}, {"carrier": "timestamp", "nullable": False}), datetime(2026, 11, 5, 16, 20, 30, 123456, tzinfo=timezone.utc))
        self.assertEqual(decode_result_literal({"uuid": "123e4567-e89b-12d3-a456-426614174000"}, {"carrier": "uuid", "nullable": False}), UUID("123e4567-e89b-12d3-a456-426614174000"))
        self.assertEqual(decode_result_literal({"bits128Hex": "00" * 16}, {"carrier": "bits128", "nullable": False}), bytes(16))
        self.assertEqual(decode_result_literal({"floatToken": "1.25e2"}, {"carrier": "float", "nullable": False}), 125.0)
        self.assertEqual(decode_result_literal({"integerToken": str(2**120)}, {"carrier": "integer", "nullable": False}), 2**120)
        with localcontext() as context:
            context.prec = 3
            decimal = decode_result_literal({"decimalToken": "12345678901234567890123456.123456789012"}, {"carrier": "decimal", "nullable": False})
        self.assertEqual(decimal, Decimal("12345678901234567890123456.123456789012"))
        self.assertTrue(fits_native_type(decimal, {"kind": "numeric", "precision": 38, "scale": 12}))
        self.assertFalse(fits_native_type("12345", {"kind": "char", "length": 4}))
        for carrier, wrapper, value in (
            ("date", "date", "2026-02-30"),
            ("timestamp", "timestamp", "2026-11-05T16:20:30Z"),
            ("uuid", "uuid", "not-a-uuid"),
            ("bits128", "bits128Hex", "00" * 15),
            ("float", "floatToken", "1e9999"),
        ):
            with self.subTest(carrier=carrier), self.assertRaises(GeneratedExecutionError):
                decode_result_literal({wrapper: value}, {"carrier": carrier, "nullable": False})

    def test_advanced_issuer_result_codecs_bind_decoder_to_native_type_and_oid(self):
        cases = (
            ("uuid", {"kind": "uuid"}, 2950, "weft.postgresql18.uuid/1", {"uuid": "123e4567-e89b-12d3-a456-426614174000"}),
            ("bits128", {"kind": "bytea"}, 17, "weft.postgresql18.bits128/1", {"bits128Hex": "00" * 16}),
            ("date", {"kind": "date"}, 1082, "weft.postgresql18.date/1", {"date": "2026-11-05"}),
            ("timestamp", {"kind": "timestamptz"}, 1184, "weft.postgresql18.timestamp/1", {"timestamp": "2026-11-05T16:20:30.123456Z"}),
        )
        for carrier, native_type, oid, decoder_profile, literal in cases:
            with self.subTest(carrier=carrier):
                codec = {
                    "profile": "weft.query-result-codec/1", "carrier": carrier, "nullable": False,
                    "nativeType": native_type, "oid": oid,
                    "decoder": {"op": "decode-native-result", "profile": decoder_profile},
                    "refinements": {"profile": "weft.query-result-refinements/1", "facets": {}, "allowedValues": []},
                }
                self.assertIsNotNone(run_issued_result_codec(codec, literal, carrier=carrier, nullable=False, native_type=native_type, oid=oid))
                bad = {**codec, "oid": oid + 1}
                with self.assertRaises(GeneratedExecutionError):
                    run_issued_result_codec(bad, literal, carrier=carrier, nullable=False, native_type=native_type, oid=oid)

    def test_manifest_accepts_only_the_additive_successor_abi8_profile(self):
        value = {
            "version": "weft.generated-execution/1",
            "artifactId": "join8-fixture",
            "artifactDigest": "a" * 64,
            "source": {
                "documentId": "demo",
                "coreVersion": "0.10.0",
                "sha256": "b" * 64,
                "moduleIds": ["demo"],
                "bundleInputDigest": "c" * 64,
            },
            "generator": {
                "umfDistribution": "umf-codegen",
                "umfVersion": "0.1.0a8",
                "umfSourceDigest": "d" * 64,
                "weftDistribution": "weft-sql",
                "weftVersion": "0.4.67.dev1",
                "weftSourceDigest": "e" * 64,
                "abi": "weft.generated-execution/1",
            },
            "executor": {"abiMajor": 1, "minMinor": 8, "maxMinor": 8, "packageId": "umf-access-generated-executor"},
            "target": {"id": "postgresql18", "profile": "pg18/1", "version": "18", "bindingDigest": "f" * 64},
            "algebra": {"profile": "weft.generated-read-algebra/8", "algebraPath": "algebra/read.json"},
            "programs": {},
            "inventory": {"algebra/read.json": "1" * 64},
            "provenance": {"receiptDigest": "2" * 64, "issuer": "test-build", "buildId": "run-8"},
        }
        self.assertEqual(validate_manifest_shape(value)["executor"]["minMinor"], 8)

    def test_owner_qualified_call_round_trips_with_default_and_empty_selection(self):
        call = GeneratedJoinedReadCall(
            root_module="demo",
            root_record="Task",
            relationship_module="demo",
            relationship_id="TaskNote",
            selection=(
                GeneratedJoinedField("demo", "Task", "demo/taskId"),
                GeneratedJoinedField("demo", "Note", "demo/id"),
            ),
            where=GeneratedJoinedAnd(
                (
                    GeneratedJoinedAtom("demo", "Task", "isOpen", ({"boolean": True},)),
                    GeneratedJoinedNot(
                        GeneratedJoinedAtom("demo", "Note", "isArchived", ())
                    ),
                )
            ),
            orders=(GeneratedJoinedOrder("demo", "Note", "byCreated"),),
            limit=None,
        )
        wire = call.to_mapping()
        self.assertEqual(wire["version"], "umf.generated-read-call/3")
        self.assertIsNone(wire["limit"])
        self.assertEqual(GeneratedJoinedReadCall.from_mapping(wire), call)
        default_root_row = GeneratedJoinedReadCall.from_mapping(
            {**wire, "selection": None}
        )
        empty_projection = GeneratedJoinedReadCall.from_mapping(
            {**wire, "selection": []}
        )
        self.assertIsNone(default_root_row.selection)
        self.assertEqual(empty_projection.selection, ())
        with self.assertRaises(ValueError):
            GeneratedJoinedField("demo", "Task", "taskId")

    def test_wire_call_rejects_unknown_members_duplicate_json_keys_and_bad_bounds(self):
        base = {
            "version": "umf.generated-read-call/3",
            "root": {"module": "demo", "record": "Task"},
            "join": {"module": "demo", "relationship": "TaskNote"},
            "selection": [],
            "where": None,
            "orders": [],
            "limit": None,
            "terminal": "all",
        }
        with self.assertRaisesRegex(ValueError, "envelope"):
            GeneratedJoinedReadCall.from_mapping({**base, "sql": "SELECT 1"})
        with self.assertRaisesRegex(ValueError, "limit"):
            GeneratedJoinedReadCall.from_mapping({**base, "limit": 0})
        with self.assertRaisesRegex(ValueError, "terminal"):
            GeneratedJoinedReadCall.from_mapping({**base, "terminal": "first"})
        with self.assertRaises(ValueError):
            GeneratedJoinedReadCall.from_json(
                b'{"version":"umf.generated-read-call/3","version":"bad"}'
            )
        with self.assertRaises(ValueError):
            GeneratedJoinedReadResult.from_json(b'{"version":"one","version":"two"}')
        with self.assertRaises(ValueError):
            GeneratedJoinedReadCall.from_mapping({**base, "oversized": "x" * (4 * 1024 * 1024 + 1)})
        deeply_nested = {**base, "oversized": None}
        cursor = deeply_nested
        for _ in range(130):
            child = {}
            cursor["oversized"] = child
            cursor = child
        with self.assertRaises(ValueError):
            GeneratedJoinedReadCall.from_mapping(deeply_nested)


if __name__ == "__main__":
    unittest.main()

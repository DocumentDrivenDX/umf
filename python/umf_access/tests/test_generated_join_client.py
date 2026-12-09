# SPDX-License-Identifier: MIT OR Apache-2.0
"""Client-side owner-aware join calls over an issued Rust v8 fixture."""
from __future__ import annotations

import asyncio
import hashlib
import importlib
import json
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from umf_access.dsl import RequiredJoin
from umf_access.unified.generated_client import GeneratedClient, GeneratedFieldBinding
from umf_access.unified.session_policy import GeneratedNativeError, SessionError
from umf_access_generated_executor import GeneratedJoinedReadCall, GeneratedJoinedReadRoot
from umf_access_generated_executor import canonical_json

_FIXTURE = Path(__file__).parent / "fixtures" / "generated-join8-positive"
sys.path.insert(0, str(_FIXTURE))
_models = importlib.import_module("sdk_source.models")


class _FakeNative:
    def __init__(self, *, algebra: dict[str, object], schema: str, token: str):
        self.module = "demo"
        self.read_profile = "weft.generated-read-algebra/8"
        self.algebra_json = json.dumps(algebra, sort_keys=True, separators=(",", ":")).encode()
        self.algebra_digest = hashlib.sha256(self.algebra_json).hexdigest()
        self.source_digest = schema
        self.target_binding_digest = "b" * 64
        self.artifact_digest = "a" * 64
        self.receipt_digest = "c" * 64
        self.target = SimpleNamespace(id="postgresql18")
        self.token = token
        self.identity_calls: list[GeneratedJoinedReadCall] = []
        self.validated: list[tuple[object, object]] = []
        roots = []
        for root_id, root in algebra["roots"].items():
            catalog = root.get("requiredInnerJoins", {}).get("relationships", {})
            for identity, descriptor in catalog.items():
                if descriptor.get("status") != "unsupported":
                    relation_module, relation_id = identity.split("/", 1)
                    roots.append(GeneratedJoinedReadRoot(
                        root_id, root["module"], root["record"], relation_module, relation_id
                    ))
        self.joined_read_roots = tuple(roots)

    def joined_read_identity(self, call: object) -> str:
        if type(call) is not GeneratedJoinedReadCall:
            raise GeneratedNativeError("UNSUPPORTED")
        self.identity_calls.append(call)
        return hashlib.sha256(canonical_json(call.to_mapping())).hexdigest()

    def validate_joined_read_result(self, result: object, call: object) -> bool:
        self.validated.append((result, call))
        return isinstance(result, dict) and set(result) in ({"schema", "table"}, {"schema", "error"})


def _make_client(algebra: dict[str, object], invoke):
    schema = algebra["source"]["modelSha256"]
    fake = _FakeNative(algebra=algebra, schema=schema, token="native")

    with patch("umf_access.unified.generated_binding.GeneratedNativeTableBinding", type(fake)):
        client = GeneratedClient.from_host(fake, invoke)
    records = {}
    for record_name in ("Task", "Note"):
        row_type = getattr(_models, record_name)
        root = algebra["roots"][f"demo/{record_name}"]
        attr_by_field = {(module, element): attr for module, element, attr in row_type.UMF_FIELDS}
        fields = []
        default = []
        for field_id in root["defaultSelection"]:
            item = root["fields"][field_id]
            source = item["sourceField"]
            attribute = attr_by_field[(source["module"], source["element"])]
            column = getattr(row_type.c, attribute)
            predicates = {
                entry["operator"]: identity
                for identity, entry in root["predicates"].items()
                if entry["fieldId"] == field_id
            }
            orders = {
                entry["direction"]: identity
                for identity, entry in root["orders"].items()
                if entry["fieldId"] == field_id
            }
            fields.append(GeneratedFieldBinding(column.ref, attribute, item["output"]["carrier"], item["output"], predicates, orders))
            default.append(column.ref)
        key_module = importlib.import_module("sdk_source.keys")
        key_type = getattr(key_module, record_name + "Key")
        facade = client.model(
            "demo", record_name, row_type, tuple(fields), tuple(default), root["maxRows"],
            schema, fake.target_binding_digest, fake.algebra_digest,
            key_type=key_type, key_id=root["primaryKeyId"],
        )
        records[record_name] = facade
    return client, fake, records


class GeneratedJoinClientTests(unittest.TestCase):
    def setUp(self):
        self.algebra = json.loads((_FIXTURE / "generated-read-algebra-v8.json").read_text())

    def test_required_join_preserves_prejoin_chain_and_owner_scopes_mixed_selection(self):
        calls: list[dict[str, object]] = []

        async def invoke(wire):
            calls.append(wire)
            call = GeneratedJoinedReadCall.from_mapping(wire)
            self.assertEqual(call.root_record, "Task")
            self.assertEqual(call.relationship_id, "TaskNote")
            frame = {
                "version": "umf.generated-read-result/3",
                "artifactId": "join8", "artifactDigest": "a" * 64,
                "receiptDigest": "c" * 64, "sourceDigest": self.algebra["source"]["modelSha256"],
                "targetBindingDigest": "b" * 64,
                "algebraDigest": hashlib.sha256(json.dumps(self.algebra, sort_keys=True, separators=(",", ":")).encode()).hexdigest(),
                "root": {"module": "demo", "record": "Task"},
                "relationship": {"module": "demo", "id": "TaskNote"},
                "callDigest": "0" * 64,
                "selection": [],
                "rows": [[1, {"string": "root-value"}, {"string": "target-value"}]],
            }
            # The fake native boundary accepts the envelope; pure executor result
            # validation is covered separately by the executor test suite.
            return {"schema": self.algebra["source"]["modelSha256"], "table": frame}

        client, native, records = _make_client(self.algebra, invoke)
        task, note = records["Task"], records["Note"]
        relation = task.c.task_note
        self.assertIs(type(relation), RequiredJoin)
        root_filter = task.c.task_owner == "alice"
        terminal = (
            task.objects.filter(root_filter)
            .order_by(task.c.task_value.asc())
            .limit(17)
            .join(relation)
            .filter(note.c.payload == "visible")
            .order_by(note.c.payload.desc())
            .select(task.c.task_value, note.c.payload)
            .all()
        )
        result = asyncio.run(client.run(terminal))
        self.assertEqual(result, [("root-value", "target-value")])
        self.assertEqual(len(calls), 1)
        call = GeneratedJoinedReadCall.from_mapping(calls[0])
        self.assertEqual(call.limit, 17)
        self.assertEqual([(item.owner_record, item.field_id) for item in call.selection], [
            ("Task", "demo/taskValue"), ("Note", "demo/payload")
        ])
        self.assertEqual(len(native.identity_calls), 1)
        self.assertEqual(len(native.validated), 1)

    def test_default_root_row_and_empty_projection_keep_row_shape(self):
        client, _native, records = _make_client(self.algebra, lambda _wire: None)
        task = records["Task"]
        terminal = task.objects.join(task.c.task_note).all()
        # Default row decoding is exercised via a small async callback.
        async def invoke(wire):
            GeneratedJoinedReadCall.from_mapping(wire)
            tags = [{"string": "t1"}, {"string": "alice"}, {"string": "root-value"}]
            table = {
                "version": "umf.generated-read-result/3", "artifactId": "join8", "artifactDigest": "a" * 64,
                "receiptDigest": "c" * 64, "sourceDigest": self.algebra["source"]["modelSha256"], "targetBindingDigest": "b" * 64,
                "algebraDigest": client.algebra_digest, "root": {"module": "demo", "record": "Task"},
                "relationship": {"module": "demo", "id": "TaskNote"}, "callDigest": "0" * 64,
                "selection": [], "rows": [[1, *tags]],
            }
            return {"schema": client.source_digest, "table": table}
        client._invoke = invoke
        rows = asyncio.run(client.run(terminal))
        self.assertEqual((rows[0].task_id, rows[0].task_owner, rows[0].task_value), ("t1", "alice", "root-value"))
        empty = task.objects.join(task.c.task_note).select().all()
        async def empty_invoke(_wire):
            return {"schema": client.source_digest, "table": {
                "version": "umf.generated-read-result/3", "artifactId": "join8", "artifactDigest": "a" * 64,
                "receiptDigest": "c" * 64, "sourceDigest": client.source_digest, "targetBindingDigest": client.target_binding_digest,
                "algebraDigest": client.algebra_digest, "root": {"module": "demo", "record": "Task"},
                "relationship": {"module": "demo", "id": "TaskNote"}, "callDigest": "0" * 64,
                "selection": [], "rows": [[1]],
            }}
        client._invoke = empty_invoke
        self.assertEqual(asyncio.run(client.run(empty)), [()])

    def test_foreign_join_alias_left_optional_and_multihop_are_refused(self):
        async def invoke(_wire):
            return {}
        client, _native, records = _make_client(self.algebra, invoke)
        other, _other_native, other_records = _make_client(self.algebra, invoke)
        task = records["Task"]
        foreign = other_records["Task"].c.task_note
        with self.assertRaises(TypeError):
            task.objects.join(foreign)
        with self.assertRaises(SessionError):
            task.objects.join(task.c.task_note, how="left")
        with self.assertRaises(TypeError):
            task.objects.join(_models.Task.c.task_note)
        joined = task.objects.join(task.c.task_note)
        with self.assertRaises(SessionError):
            joined.join(task.c.task_note)
        self.assertIsNot(client, other)

    def test_unsupported_relationship_catalog_entry_stays_unavailable(self):
        changed = json.loads(json.dumps(self.algebra))
        changed["roots"]["demo/Task"]["requiredInnerJoins"]["relationships"]["demo/TaskNote"] = {
            "status": "unsupported", "reason": "test-refusal"
        }
        client, _native, records = _make_client(changed, lambda _wire: None)
        self.assertIs(type(records["Task"].c.task_note), RequiredJoin)
        with self.assertRaises(SessionError):
            records["Task"].objects.join(records["Task"].c.task_note)

if __name__ == "__main__":
    unittest.main()

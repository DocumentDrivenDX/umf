# SPDX-License-Identifier: MIT OR Apache-2.0
"""Typed DTO boundary checks for generated ordinary Page/6."""
from __future__ import annotations

import unittest
from dataclasses import dataclass
from types import SimpleNamespace
from typing import ClassVar
import hashlib
import json
from pathlib import Path
from pydantic import BaseModel

from umf_access.dsl import FieldRef
from umf_access.generated import GeneratedClient, GeneratedFieldBinding, GeneratedNativeTableBinding, GeneratedReadQuery
from umf_access.pages import StaleContinuation
from umf_access.unified import AsyncSession, GeneratedNativeError, SessionError, SessionPolicy
from umf_access.unified.generated_page import decode_page_result
from umf_access_generated_executor import (
    GeneratedOrdinaryPageCall,
    GeneratedOrdinaryPagePosition,
    GeneratedFiles,
    GeneratedManifest,
    TargetBinding,
    TrustedArtifactRef,
    GeneratedExecutionError,
    GeneratedReadAtom,
    canonical_json,
    prepare_generated,
)


@dataclass
class TaskKey:
    key: str
    UMF_KEY: ClassVar[bool] = True
    KEY_IDENTITY: ClassVar[dict[str, str]] = {"module": "board", "element": "Task", "key": "primary"}
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("board", "key", "key"),)


class GeneratedPageClientTests(unittest.TestCase):
    def test_public_query_generic_remains_two_parameter_compatible(self):
        self.assertEqual(len(GeneratedReadQuery.__parameters__), 2)
        self.assertIs(GeneratedReadQuery[object, object], GeneratedReadQuery[object, object])

    def record(self, selection=()):
        page = {
            "fieldOutputs": [], "templateSha256": "d" * 64,
            "hiddenKeyOutput": {"carrier": "string", "name": "__key", "nullable": False},
        }
        fixed = {"issuedProgramDigest": "e" * 64}
        root = {"ordinaryPage": {"status": "eligible", "page": page, "continuation": {"fixed": fixed}}}
        client = SimpleNamespace(
            source_digest="a" * 64,
            target_binding_digest="c" * 64,
            algebra_digest="f" * 64,
            artifact_digest="1" * 64,
            receipt_digest="2" * 64,
            _native=SimpleNamespace(artifact_digest="1" * 64, receipt_digest="2" * 64),
            _issued_root=lambda _module, _record: root,
        )
        return SimpleNamespace(
            client=client,
            module="board",
            record="Task",
            default_selection=selection,
            columns={},
            key_type=TaskKey,
        )

    def frame(self, *, rows, identity="b" * 64):
        return {
            "version": "umf.generated-ordinary-page-result/1",
            "sourceDigest": "a" * 64,
            "targetBindingDigest": "c" * 64,
            "artifactDigest": "1" * 64,
            "receiptDigest": "2" * 64,
            "algebraInventoryDigest": "f" * 64,
            "issuedProgramDigest": "e" * 64,
            "pageTemplateSha256": "d" * 64,
            "rootId": "board/Task",
            "size": 1,
            "selectedFieldIds": [],
            "module": "board",
            "record": "Task",
            "identityDigest": identity,
            "fields": [],
            "rows": rows,
        }

    def test_empty_projection_and_exact_full_page_keep_hidden_key_continuation(self):
        record = self.record()
        call = GeneratedOrdinaryPageCall("board/Task", (), None, 1)
        frame = self.frame(rows=[{"ordinal": 1, "key": {"string": "k1"}, "values": []}])
        result = decode_page_result({"schema": "a" * 64, "table": frame}, record, (), call, bytes.fromhex("b" * 64))
        self.assertEqual(result.items, ((),))
        self.assertEqual(result.next_after.key, TaskKey("k1"))
        self.assertEqual(result.next_after.sort_values, ("k1",))
        self.assertEqual(result.next_after.identity_digest, "b" * 64)
        self.assertIsNone(result.next_after.owner_cursor)
        self.assertEqual(result.next_after.snapshot_versions, ())

    def test_lookahead_row_is_hidden_and_deleted_or_empty_page_exhausts(self):
        record = self.record()
        call = GeneratedOrdinaryPageCall("board/Task", (), None, 1)
        with_lookahead = self.frame(rows=[
            {"ordinal": 1, "key": {"string": "k1"}, "values": []},
            {"ordinal": 2, "key": {"string": "k2"}, "values": []},
        ])
        result = decode_page_result({"schema": "a" * 64, "table": with_lookahead}, record, (), call, bytes.fromhex("b" * 64))
        self.assertEqual(result.items, ((),))
        self.assertEqual(result.next_after.key, TaskKey("k1"))
        self.assertIsNone(decode_page_result({"schema": "a" * 64, "table": self.frame(rows=[])}, record, (), call, bytes.fromhex("b" * 64)).next_after)

    def test_malformed_lookahead_and_initial_identity_are_rejected(self):
        record = self.record()
        call = GeneratedOrdinaryPageCall("board/Task", (), None, 1)
        visible = {"ordinal": 1, "key": {"string": "k1"}, "values": []}
        for bad_extra in (
            {"ordinal": 3, "key": {"string": "k2"}, "values": []},
            {"ordinal": 2, "key": {"string": 2}, "values": []},
            {"ordinal": 2, "key": {"string": "k2"}, "values": [{"string": "unexpected"}]},
        ):
            with self.subTest(bad_extra=bad_extra), self.assertRaises(SessionError):
                decode_page_result(
                    {"schema": "a" * 64, "table": self.frame(rows=[visible, bad_extra])},
                    record, (), call, bytes.fromhex("b" * 64),
                )
        with self.assertRaises(SessionError):
            decode_page_result(
                {"schema": "a" * 64, "table": self.frame(rows=[], identity="c" * 64)},
                record, (), call, bytes.fromhex("b" * 64),
            )

    def test_unresumable_hidden_key_refuses_full_page_instead_of_dropping_cursor(self):
        record = self.record()
        call = GeneratedOrdinaryPageCall("board/Task", (), None, 1)
        too_large = "x" * 30_000
        with self.assertRaises(GeneratedNativeError) as raised:
            decode_page_result(
                {"schema": "a" * 64, "table": self.frame(rows=[{
                    "ordinal": 1, "key": {"string": too_large}, "values": []
                }])},
                record, (), call, bytes.fromhex("b" * 64),
            )
        self.assertEqual(raised.exception.code, "LIMIT_EXCEEDED")

    def test_changed_continuation_identity_maps_to_public_stale_continuation(self):
        record = self.record()
        position = GeneratedOrdinaryPagePosition(bytes.fromhex("c" * 64), "k1", "k1")
        call = GeneratedOrdinaryPageCall("board/Task", (), None, 1, position)
        frame = self.frame(rows=[], identity="b" * 64)
        with self.assertRaises(SessionError):
            decode_page_result({"schema": "a" * 64, "table": frame}, record, (), call, bytes.fromhex("c" * 64))

    def test_fixed_native_error_frames_keep_stale_and_native_error_types(self):
        record = self.record()
        after = GeneratedOrdinaryPagePosition(bytes.fromhex("b" * 64), "k1", "k1")
        call = GeneratedOrdinaryPageCall("board/Task", (), None, 1, after)
        stale = {"schema": "a" * 64, "error": {"code": "INVALID_CURSOR"}}
        with self.assertRaises(StaleContinuation):
            decode_page_result(stale, record, (), call, bytes.fromhex("b" * 64))
        denied = {"schema": "a" * 64, "error": {"code": "DENIED"}}
        with self.assertRaises(GeneratedNativeError) as raised:
            decode_page_result(denied, record, (), call, bytes.fromhex("b" * 64))
        self.assertEqual(raised.exception.code, "DENIED")
        malformed = {"schema": "a" * 64, "error": {"code": "DENIED", "detail": "ignored"}}
        with self.assertRaises(SessionError):
            decode_page_result(malformed, record, (), call, bytes.fromhex("b" * 64))

    def test_accepted_v6_page_uses_full_native_field_metadata_while_row_bindings_stay_base(self):
        evidence = Path(__file__).resolve().parents[3] / "docs/helix/04-build/evidence/generated-ordinary-page-v6-build-20261105"
        algebra_bytes = (evidence / "algebra/read.json").read_bytes()
        algebra = json.loads(algebra_bytes)
        manifest = json.loads((evidence / "manifest.json").read_bytes())
        receipt = json.loads((evidence / "receipt-ref.json").read_bytes())
        root = algebra["roots"]["demo/Note"]
        page = root["ordinaryPage"]["page"]
        fixed = root["ordinaryPage"]["continuation"]["fixed"]

        class Note(BaseModel):
            id: str
            owner: str
            UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "id", "id"), ("demo", "owner", "owner"))

        @dataclass
        class NoteKey:
            id: str
            UMF_KEY: ClassVar[bool] = True
            KEY_IDENTITY: ClassVar[dict[str, str]] = {"module": "demo", "element": "Note", "key": root["primaryKeyId"]}
            UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "id", "id"),)

        source_digest = manifest["source"]["sha256"]
        client = SimpleNamespace(
            source_digest=source_digest,
            target_binding_digest=manifest["target"]["bindingDigest"],
            algebra_digest=hashlib.sha256(algebra_bytes).hexdigest(),
            artifact_digest=manifest["artifactDigest"],
            receipt_digest=receipt["receiptDigest"],
            _native=SimpleNamespace(artifact_digest=manifest["artifactDigest"], receipt_digest=receipt["receiptDigest"]),
            _issued_root=lambda _module, _record: root,
        )
        fields = tuple(FieldRef("demo", "Note", name, field_module="demo") for name in ("id", "owner"))
        columns = {}
        descriptors = []
        for field in page["fieldOutputs"]:
            field_id = field["fieldId"]
            source = field["sourceField"]
            base = root["fields"][field_id]["output"]
            attr = source["element"]
            columns[("demo", attr)] = SimpleNamespace(_binding=SimpleNamespace(output=base, attribute=attr))
            descriptors.append({"field": source, "output": field["output"]})
        record = SimpleNamespace(
            client=client, module="demo", record="Note", row_type=Note,
            default_selection=fields, columns=columns, key_type=NoteKey,
        )
        call = GeneratedOrdinaryPageCall("demo/Note", ("demo/id", "demo/owner"), None, 1)
        frame = {
            "version": "umf.generated-ordinary-page-result/1",
            "sourceDigest": source_digest,
            "targetBindingDigest": manifest["target"]["bindingDigest"],
            "artifactDigest": manifest["artifactDigest"],
            "receiptDigest": receipt["receiptDigest"],
            "algebraInventoryDigest": hashlib.sha256(algebra_bytes).hexdigest(),
            "issuedProgramDigest": fixed["issuedProgramDigest"],
            "pageTemplateSha256": page["templateSha256"],
            "rootId": "demo/Note", "size": 1,
            "selectedFieldIds": ["demo/id", "demo/owner"],
            "module": "demo", "record": "Note", "identityDigest": "b" * 64,
            "fields": descriptors,
            "rows": [{"ordinal": 1, "key": {"string": "n1"}, "values": [{"string": "n1"}, {"string": "alice"}]}],
        }
        result = decode_page_result({"schema": source_digest, "table": frame}, record, fields, call, bytes.fromhex("b" * 64))
        self.assertEqual(result.items, (("n1", "alice"),))
        self.assertEqual(record.columns[("demo", "id")]._binding.output, root["fields"]["demo/id"]["output"])

    def test_runtime_page_terminal_is_inert_then_dispatches_a_pinned_dto(self):
        evidence = Path(__file__).resolve().parents[3] / "docs/helix/04-build/evidence/generated-ordinary-page-v6-build-20261105"
        manifest_value = json.loads((evidence / "manifest.json").read_bytes())
        manifest = GeneratedManifest.from_json(canonical_json(manifest_value))
        files = GeneratedFiles.from_mapping({
            "algebra/read.json": (evidence / "algebra/read.json").read_bytes(),
            "native/native-table-source.json": (evidence / "native/native-table-source.json").read_bytes(),
        })
        receipt = json.loads((evidence / "receipt-ref.json").read_bytes())
        target_value = manifest.value["target"]
        trusted = TrustedArtifactRef(
            artifact_id=manifest.value["artifactId"],
            artifact_digest=manifest.value["artifactDigest"],
            receipt_digest=receipt["receiptDigest"], payload_digest=receipt["payloadDigest"],
            source_digest=manifest.value["source"]["sha256"],
            target_binding_digest=target_value["bindingDigest"],
            inventory=tuple(sorted(manifest.value["inventory"].items())),
            issuer=receipt["issuer"], build_id=receipt["buildId"],
        )
        target = TargetBinding(target_value["id"], target_value["profile"], target_value["version"], target_value["bindingDigest"])
        executor = prepare_generated(manifest, files, trusted, target)
        root = json.loads(files.mapping["algebra/read.json"])["roots"]["demo/Note"]
        schema = executor.native_table.native_source["configuration"]["schema"]
        session = AsyncSession(lambda _identity: None, SessionPolicy({"alice": "demo_person"}, {}, schema, catalog_only=True))
        native = GeneratedNativeTableBinding.from_generated(
            session, executor.native_table, {}, executor,
            cursor_secret=b"c" * 32, outcome_secret=b"o" * 32, target=target,
        )
        calls = []
        tamper_identity = [False]

        class Note(BaseModel):
            id: str
            owner: str
            UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "id", "id"), ("demo", "owner", "owner"))

        @dataclass
        class NoteKey:
            id: str
            UMF_KEY: ClassVar[bool] = True
            KEY_IDENTITY: ClassVar[dict[str, str]] = {"module": "demo", "element": "Note", "key": root["primaryKeyId"]}
            UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (("demo", "id", "id"),)

        async def invoke(call):
            calls.append(call)
            prepared = executor.prepare_ordinary_page(call)
            outputs = {item["fieldId"]: item for item in root["ordinaryPage"]["page"]["fieldOutputs"]}
            return {"schema": native.source_digest, "table": {
                "version": "umf.generated-ordinary-page-result/1",
                "sourceDigest": native.source_digest,
                "targetBindingDigest": native.target_binding_digest,
                "artifactDigest": native.artifact_digest,
                "receiptDigest": native.receipt_digest,
                "algebraInventoryDigest": native.algebra_digest,
                "issuedProgramDigest": root["ordinaryPage"]["continuation"]["fixed"]["issuedProgramDigest"],
                "pageTemplateSha256": root["ordinaryPage"]["page"]["templateSha256"],
                "rootId": call.root_id, "size": call.size,
                "selectedFieldIds": list(call.selected_field_ids),
                "module": "demo", "record": "Note",
                "identityDigest": (
                    ("f" if prepared.identity_digest.hex()[0] != "f" else "e")
                    if tamper_identity[0]
                    else prepared.identity_digest.hex()[0]
                ) + prepared.identity_digest.hex()[1:],
                "fields": [{"field": outputs[item]["sourceField"], "output": outputs[item]["output"]} for item in call.selected_field_ids],
                "rows": [] if call.after is not None else [
                    {"ordinal": 1, "key": {"string": "n1"}, "values": [{"string": "n1"}, {"string": "alice"}]}
                ],
            }}

        client = GeneratedClient.from_host(native, invoke)
        refs = tuple(FieldRef("demo", "Note", name, field_module="demo") for name in ("id", "owner"))
        bindings = []
        for field in refs:
            field_id = f"demo/{field.field}"
            predicates = {item["operator"]: identity for identity, item in root["predicates"].items() if item["fieldId"] == field_id}
            orders = {item["direction"]: identity for identity, item in root["orders"].items() if item["fieldId"] == field_id}
            output = root["fields"][field_id]["output"]
            bindings.append(GeneratedFieldBinding(field, field.field, output["carrier"], output, predicates, orders))
        model = client.model("demo", "Note", Note, tuple(bindings), refs, root["maxRows"], native.source_digest, native.target_binding_digest, native.algebra_digest, key_type=NoteKey, key_id=root["primaryKeyId"])
        terminal = model.objects.page(size=1)
        self.assertEqual(calls, [])

        async def run_once():
            return await client.run(terminal)

        import asyncio
        result = asyncio.run(run_once())
        self.assertEqual(tuple(item.owner for item in result.items), ("alice",))
        self.assertEqual(result.next_after.key, NoteKey("n1"))
        self.assertEqual(len(calls), 1)
        self.assertIs(type(calls[0]), GeneratedOrdinaryPageCall)
        resumed = model.objects.page(size=1, after=result.next_after)
        next_result = asyncio.run(client.run(resumed))
        self.assertEqual(next_result.items, ())
        self.assertIsNone(next_result.next_after)
        self.assertEqual(calls[1].after.key, {"string": "n1"})
        self.assertEqual(calls[1].after.sort_value, {"string": "n1"})
        from umf_access.dsl import Continuation
        with self.assertRaises(SessionError):
            model.objects.page(
                size=1,
                after=Continuation(NoteKey("n1"), ("different",), result.next_after.identity_digest),
            )
        tamper_identity[0] = True
        with self.assertRaises(SessionError):
            asyncio.run(client.run(model.objects.page(size=1)))

        original = calls[0]
        position = calls[1].after
        with self.assertRaises(GeneratedExecutionError):
            executor.prepare_ordinary_page(GeneratedOrdinaryPageCall(original.root_id, original.selected_field_ids, original.where, 2, position))
        with self.assertRaises(GeneratedExecutionError):
            executor.prepare_ordinary_page(GeneratedOrdinaryPageCall(original.root_id, ("demo/id",), original.where, 1, position))
        owner_eq = next(identity for identity, value in root["predicates"].items() if value["fieldId"] == "demo/owner" and value["operator"] == "eq")
        changed_filter = GeneratedReadAtom(owner_eq, ({"string": "bob"},))
        with self.assertRaises(GeneratedExecutionError):
            executor.prepare_ordinary_page(GeneratedOrdinaryPageCall(original.root_id, original.selected_field_ids, changed_filter, 1, position))


if __name__ == "__main__":
    unittest.main()

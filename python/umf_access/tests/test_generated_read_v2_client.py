# SPDX-License-Identifier: MIT OR Apache-2.0
"""G3 typed client preserves Boolean expression and terminal result types."""
from __future__ import annotations

import json
import sys
import unittest
from dataclasses import dataclass
from pathlib import Path
from typing import ClassVar

from umf_access.dsl import FieldRef
from umf_access.generated import (
    GeneratedClient,
    GeneratedFieldBinding,
    GeneratedNativeTableBinding,
)
from umf_access.unified import AsyncSession, SessionPolicy
from umf_access_generated_executor import GeneratedReadCallV2, prepare_generated

_EXECUTOR_TESTS = Path(__file__).resolve().parents[2] / "umf_access_generated_executor" / "tests"
sys.path.insert(0, str(_EXECUTOR_TESTS))
from test_read_algebra import read_artifact_v2


@dataclass
class Task:
    owner: str = ""
    UMF_FIELDS = (("board", "owner", "owner"),)


@dataclass
class TaskKey:
    owner: str
    UMF_KEY: ClassVar[bool] = True
    KEY_IDENTITY: ClassVar[dict[str, str]] = {
        "module": "board",
        "element": "Task",
        "key": "primary",
    }
    UMF_FIELDS: ClassVar[tuple[tuple[str, str, str], ...]] = (
        ("board", "owner", "owner"),
    )


class GeneratedReadV2ClientTests(unittest.IsolatedAsyncioTestCase):
    async def asyncSetUp(self) -> None:
        manifest, files, trusted, target = read_artifact_v2()
        self.executor = prepare_generated(manifest, files, trusted, target)
        self.algebra = json.loads(files.mapping["algebra/read.json"])
        session = AsyncSession(lambda _identity: None, SessionPolicy({"alice": "board_person"}, {}, "board", catalog_only=True))
        self.binding = GeneratedNativeTableBinding.from_generated(
            session,
            self.executor.native_table,
            {},
            self.executor,
            cursor_secret=b"c" * 32,
            outcome_secret=b"o" * 32,
            target=target,
        )
        self.calls = []
        async def invoke(wire_call):
            call = GeneratedReadCallV2.from_mapping(wire_call)
            self.calls.append(call)
            field = {"module": "board", "element": "owner"}
            column = self.algebra["roots"]["board/Task"]["fields"]["board/owner"]["output"]
            if call.terminal in {"count", "exists"}:
                value = {"integerToken": "3"} if call.terminal == "count" else {"boolean": True}
                return {"schema": self.executor.native_table.source_digest, "table": {
                    "version": "umf.generated-read-result/2", "kind": "scalar", "terminal": call.terminal,
                    "sourceDigest": self.executor.native_table.source_digest, "module": "board", "record": "Task", "value": value,
                }}
            rows = [] if call.terminal == "first" else [[{"string": "alice"}]]
            return {"schema": self.executor.native_table.source_digest, "table": {
                "version": "umf.generated-read-result/2", "kind": "rows", "terminal": call.terminal,
                "sourceDigest": self.executor.native_table.source_digest, "module": "board", "record": "Task",
                "columns": [{"field": field, "output": column}], "rows": rows, "cursor": None,
            }}
        self.client = GeneratedClient.from_host(self.binding, invoke)
        field = FieldRef("board", "Task", "owner", field_module="board")
        root = self.algebra["roots"]["board/Task"]
        item = root["fields"]["board/owner"]
        self.field_binding = GeneratedFieldBinding(
            field, "owner", "string", item["output"],
            {entry["operator"]: key for key, entry in root["predicates"].items() if entry["fieldId"] == "board/owner"},
            {entry["direction"]: key for key, entry in root["orders"].items() if entry["fieldId"] == "board/owner"},
        )
        self.record = self.client.model(
            "board", "Task", Task, (self.field_binding,), (field,), 50,
            self.executor.native_table.source_digest, target.binding_digest,
            self.binding.algebra_digest,
            key_type=TaskKey,
            key_id="primary",
        )

    async def test_boolean_tree_and_terminals_produce_v2_calls_and_typed_results(self):
        column = self.record.c.owner
        terminal = self.record.objects.filter((column == "alice") | ~(column == "bob")).all()
        result = await self.client.run(terminal)
        self.assertEqual(result[0].owner, "alice")
        self.assertEqual(self.calls[-1].version, "umf.generated-read-call/2")
        keyed = await self.client.run(self.record.objects.get(TaskKey("alice")))
        self.assertEqual(keyed.owner, "alice")
        first = await self.client.run(self.record.objects.first())
        self.assertIsNone(first)
        self.assertEqual(await self.client.run(self.record.objects.count()), 3)
        self.assertTrue(await self.client.run(self.record.objects.exists()))


if __name__ == "__main__":
    unittest.main()

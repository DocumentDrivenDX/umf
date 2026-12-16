# SPDX-License-Identifier: MIT OR Apache-2.0
"""The Note/Task source used by the D1 tests, and edits of it."""

import asyncio
import hashlib
import json
from pathlib import Path

from umf_access.d1 import (
    apply_prepared_d1_migration,
    inspect_prepared_d1,
    install_prepared_d1,
)

POLICY = "worker-owner/1"
SOURCE = (
    Path(__file__).resolve().parents[2]
    / "umf_access_generated_executor/tests/fixtures/generated_read_algebra_v8_genuine"
    / "root-positive/source.umf.json"
).read_bytes()


def digest(payload):
    return hashlib.sha256(payload).hexdigest()


def edited(edit, source=SOURCE):
    """Return the source after ``edit(module, tables)`` changed it in place."""
    document = json.loads(source)
    module = document["modules"][0]
    edit(module, module["extensions"]["umf.tables"]["tables"])
    return json.dumps(document).encode()


def declare_payload_update(module, _tables):
    key, field = (
        {"module": "demo", "element": element} for element in ("id", "payload")
    )
    module["extensions"]["umf.tables"]["commands"].append(
        {
            "id": "update_note_payload",
            "version": "umf.table-operation/0.1",
            "consistency": "transaction",
            "replay": "caller-key-required",
            "parameters": [
                {"id": "id", "field": key},
                {"id": "payload", "field": field},
            ],
            "body": {
                "kind": "update",
                "table": "notes",
                "where": {
                    "op": "eq",
                    "field": key,
                    "value": {"kind": "parameter", "parameter": "id"},
                },
                "values": [
                    {
                        "field": field,
                        "value": {"kind": "parameter", "parameter": "payload"},
                    }
                ],
                "returning": [key],
                "maxRows": 1,
            },
        }
    )


def install(database, artifact):
    return asyncio.run(
        install_prepared_d1(
            artifact, expected_sha256=digest(artifact), batch=database.batch
        )
    )


def inspect(database, artifact):
    return asyncio.run(
        inspect_prepared_d1(
            artifact, expected_sha256=digest(artifact), batch=database.batch
        )
    )


def migrate(database, artifact, head, batch=None):
    return asyncio.run(
        apply_prepared_d1_migration(
            artifact,
            expected_sha256=digest(artifact),
            expected_head=head,
            batch=batch or database.batch,
        )
    )

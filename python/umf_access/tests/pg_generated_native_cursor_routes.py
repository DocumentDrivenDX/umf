"""Source-level v5 route-registry proof against the isolated two-root fixture."""
import argparse
import asyncio
import hashlib
import json
import sys
import time
from contextlib import asynccontextmanager
from pathlib import Path

import psycopg
from umf_access.generated import (
    AllowedConnectionFieldProfile,
    GeneratedConnectionRoute,
    GeneratedCursorScope,
    GeneratedForwardConnectionRequest,
    GeneratedNativeTableBinding,
)
from umf_access.unified import (
    AsyncSession,
    GeneratedNativeError,
    SessionIdentity,
    SessionPolicy,
)
from umf_access_generated_executor import (
    ExecutionScope,
    GeneratedFiles,
    GeneratedGetManyCall,
    GeneratedManifest,
    GeneratedReadAtom,
    GeneratedReadCallV2,
    TargetBinding,
    TrustedArtifactRef,
    prepare_generated,
)

ROOT = Path("/private/tmp/umf-v5-pg18-two-root-20261104-run2")
DSN = "host=/private/tmp/umf-v5-pg18-socket-20261104 port=55441 user=erik dbname=postgres"
parser = argparse.ArgumentParser()
parser.add_argument("--fixture-root", default=str(ROOT))
parser.add_argument("--dsn", default=DSN)
args = parser.parse_args()
root_path = Path(args.fixture_root)
artifact_path = root_path / "artifact"
manifest = GeneratedManifest.from_json((artifact_path / "manifest.json").read_bytes())
receipt = json.loads((artifact_path / "receipt.json").read_bytes())
trust = json.loads((root_path / "trusted-artifact.json").read_bytes())
target_json = json.loads((root_path / "target.json").read_bytes())
target = TargetBinding(
    target_json["id"],
    target_json["profile"],
    target_json["version"],
    target_json["bindingDigest"],
)
files = GeneratedFiles.from_mapping(
    {
        str(path.relative_to(artifact_path)): path.read_bytes()
        for path in artifact_path.rglob("*")
        if path.is_file()
        and path.name not in {"manifest.json", "receipt.json", "trusted-artifact.json"}
    }
)
trusted = TrustedArtifactRef(
    trust["artifactId"],
    trust["artifactDigest"],
    trust["receiptDigest"],
    receipt["payloadDigest"],
    trust["sourceDigest"],
    trust["targetBindingDigest"],
    tuple((path, digest) for path, digest in trust["inventory"]),
    trust["issuer"],
    trust["buildId"],
)
executor = prepare_generated(manifest, files, trusted, target)
algebra = json.loads(executor.read_algebra_json)
reference = json.loads((root_path / "installation-reference.json").read_bytes())
native_source = executor.native_table.native_source
configuration = native_source["configuration"]
ACTOR = "generated_actor_0ddce7f5"
identity = SessionIdentity("person", "fixture-user")
policy = SessionPolicy({"fixture-user": ACTOR}, {}, configuration["schema"], catalog_only=True)
lease_counts = {"opened": 0, "closed": 0}


@asynccontextmanager
async def connect(_identity):
    connection = await psycopg.AsyncConnection.connect(args.dsn)
    lease_counts["opened"] += 1
    try:
        yield connection
    finally:
        await connection.close()
        lease_counts["closed"] += 1


def profile(root_id, fields):
    root = algebra["roots"][root_id]
    outputs = {entry["fieldId"]: entry for entry in root["forwardConnection"]["fieldOutputs"]}
    body = {
        "version": "umf.allowed-connection-fields/1",
        "scalarCodecProfile": "fixture.scalar-codec/1",
        "fields": [
            {
                "fieldId": field_id,
                "sourceField": root["fields"][field_id]["sourceField"],
                "output": outputs[field_id]["output"],
                "scalar": outputs[field_id]["output"]["carrier"],
                "nullable": outputs[field_id]["output"]["nullable"],
            }
            for field_id in sorted(fields)
        ],
    }
    return AllowedConnectionFieldProfile.from_body(body)


note_profile = profile("demo/Note", ("demo/id", "demo/owner"))
task_profile = profile("demo/Task", ("demo/task_id", "demo/task_value"))
application_digest = "a" * 64
api_digest = "b" * 64
note_scope = GeneratedCursorScope(
    "fixture-app", application_digest, api_digest, "Query.notes", note_profile.digest
)
task_scope = GeneratedCursorScope(
    "fixture-app", application_digest, api_digest, "Query.tasks", task_profile.digest
)
routes = {
    "Query.notes": GeneratedConnectionRoute("demo", "Note", note_scope, note_profile),
    "Query.tasks": GeneratedConnectionRoute("demo", "Task", task_scope, task_profile),
}
session = AsyncSession(connect, policy)
data_session = AsyncSession(connect, policy)
binding = GeneratedNativeTableBinding.from_generated(
    session,
    executor.native_table,
    reference,
    executor,
    cursor_secret=b"c" * 32,
    outcome_secret=b"o" * 32,
    target=target,
    connection_routes=routes,
)


def predicate(root_id, field_id):
    root = algebra["roots"][root_id]
    return next(
        key
        for key, item in root["predicates"].items()
        if item["fieldId"] == field_id and item["operator"] == "eq"
    )


def execution_scope(tag):
    return ExecutionScope(
        object(),
        identity,
        tag,
        time.monotonic() + 60,
        "route-lease-" + tag,
        api_digest=api_digest,
        consistency="request-snapshot/1",
    )


async def main():
    assert trust["artifactDigest"] == "bf85f3e7008cb073cb9c757277556aba6c0e121d509e389cd0b14952762bbeda"
    assert trust["sourceDigest"] == "9201dd239991e6bc42385edffaae94712dd12e8cbecd3706d172e127b2e0e4d8"
    assert target.binding_digest == "01c128ba39a73ca7d7cbb72c3fef5aee41770b2649aed40688c45f72e9726baf"
    read_scope = ExecutionScope(
        object(),
        identity,
        "strict-v5-ordinary-read",
        time.monotonic() + 60,
        "route-lease-ordinary-read",
        consistency="statement",
    )
    read_call = GeneratedReadCallV2(
        "demo",
        "Note",
        None,
        GeneratedReadAtom(predicate("demo/Note", "demo/id"), ({"string": "a"},)),
        (),
        None,
        "count",
        None,
    )
    read_result = await binding.execute_read_v3(
        read_call, identity=identity, scope=read_scope
    )
    assert read_result["table"]["terminal"] == "count"
    assert read_result["table"]["value"]["integerToken"] == "1"
    assert lease_counts["opened"] == lease_counts["closed"] == 1
    note_call = GeneratedForwardConnectionRequest(
        "Query.notes",
        "demo",
        "Note",
        ("demo/id",),
        GeneratedReadAtom(predicate("demo/Note", "demo/owner"), ({"string": ACTOR},)),
        3,
    )
    task_call = GeneratedForwardConnectionRequest(
        "Query.tasks",
        "demo",
        "Task",
        ("demo/task_value",),
        GeneratedReadAtom(predicate("demo/Task", "demo/task_owner"), ({"string": ACTOR},)),
        3,
    )
    shared_scope = execution_scope("two-root-one-held-request")
    note_prepared = binding.prepare_forward_connection(
        note_call, identity=identity, scope=shared_scope
    )
    task_prepared = binding.prepare_forward_connection(
        task_call, identity=identity, scope=shared_scope
    )
    note_root = algebra["roots"]["demo/Note"]
    get_many_call = GeneratedGetManyCall(
        "demo",
        "Note",
        note_root["primaryKeyId"],
        (({"string": "a"},),),
        ("demo/owner",),
    )
    lease_before = dict(lease_counts)
    async with binding.open_request(
        identity, shared_scope, data_session=data_session
    ) as held:
        note_result = await held.execute_forward_connection(note_prepared)
        task_result = await held.execute_forward_connection(task_prepared)
        get_many_result = await held.execute_get_many(get_many_call)
    assert note_result["edges"] and task_result["edges"]
    note_key = note_result["edges"][0]["node"]["key"]["components"][0]["string"]
    task_key = task_result["edges"][0]["node"]["key"]["components"][0]["string"]
    note_value = note_result["edges"][0]["node"]["fields"]["demo/id"]["string"]
    task_value = task_result["edges"][0]["node"]["fields"]["demo/task_value"]["string"]
    assert note_key == task_key == "a", (note_key, task_key)
    assert note_value == "a" and task_value == "task-route-value", (note_value, task_value)
    assert get_many_result["items"] == [
        {"key": [{"string": "a"}], "values": [{"string": ACTOR}]}
    ], get_many_result
    assert lease_counts["opened"] - lease_before["opened"] == 2
    assert lease_counts["closed"] - lease_before["closed"] == 2

    cross_scope = execution_scope("cross-root-cursor")
    try:
        binding.prepare_forward_connection(
            GeneratedForwardConnectionRequest(
                "Query.tasks",
                "demo",
                "Task",
                ("demo/task_value",),
                task_call.where,
                3,
                note_result["edges"][0]["cursor"],
            ),
            identity=identity,
            scope=cross_scope,
        )
    except GeneratedNativeError as error:
        assert error.code == "INVALID_CURSOR", error.code
    else:
        raise AssertionError("Note cursor was accepted by the Task route")
    assert lease_counts == lease_before | {
        "opened": lease_before["opened"] + 2,
        "closed": lease_before["closed"] + 2,
    }
    assert lease_counts["opened"] == lease_counts["closed"]
    print(
        json.dumps(
            {
                "python": sys.version.split()[0],
                "psycopg": psycopg.__version__,
                "artifactDigest": trust["artifactDigest"],
                "sourceDigest": trust["sourceDigest"],
                "targetBindingDigest": target.binding_digest,
                "referenceDigest": reference["referenceDigest"],
                "headDigest": reference["headDigest"],
                "noteKey": note_key,
                "taskKey": task_key,
                "noteValue": note_value,
                "taskValue": task_value,
                "strictV5OrdinaryRead": read_result["table"]["value"],
                "getManySharesHeldRequest": True,
                "twoRoutesOneHeldLeasePair": True,
                "crossRootCursor": "INVALID_CURSOR before lease",
                "leases": lease_counts,
            },
            sort_keys=True,
        )
    )


asyncio.run(main())
